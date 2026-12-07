/**
 * Liquid-glass scope guard.
 *
 * 唯一硬契约：关闭玻璃（`html[data-glass="off"]`，或干脆没有 `data-glass`）时，
 * 页面必须和接入玻璃前完全一致。桌面（`styles/glass.css`）与移动
 * （`mobile/mobile.css` 末尾的 Liquid glass 段）是两套并行的材质，任何一条漏掉
 * 作用域的 `backdrop-filter` 都会在「关玻璃」后留下一层模糊，而两套按钮规则的
 * 选择器一旦互相串味，就会出现「桌面规则给移动端按钮叠盒子」的双重染色。
 *
 * 这里用静态断言把契约钉住。为了不靠一条正则硬啃整份 CSS，先做一个小分块扫描器：
 * 只在「代码层」把 `{` / `}` / `;` / `,` 当作结构符——注释、字符串、`var()` 等括号
 * 内部的结构符一律跳过，所以 `var(--x, var(--y))`、`content: "{"`、
 * `@supports ((backdrop-filter: …))` 都不会打乱分块。
 */

import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

/** 测试 cwd = `dashboard/`，与 `tokens.guard.test.ts` 同一约定。 */
const GLASS_CSS_PATH = resolve(process.cwd(), "src/styles/glass.css");
const MOBILE_CSS_PATH = resolve(process.cwd(), "src/mobile/mobile.css");

/** 报告里用的仓库相对路径，方便直接点开定位。 */
const GLASS_CSS = "src/styles/glass.css";
const MOBILE_CSS = "src/mobile/mobile.css";

/** 玻璃「开」态的唯一选择器形状；没有该属性即等于关闭。 */
const GLASS_ON = /\[data-glass\s*=\s*["']on["']\]/;

/** 桌面按钮规则里排除移动端的两条属性选择器（`m-` 前缀 / 空格分隔的 ` m-`）。 */
const M_CLASS_PREFIX = /\[\s*class\s*\^=\s*["']m-["']\s*\]/;
const M_CLASS_INLINE = /\[\s*class\s*\*=\s*["']\s+m-["']\s*\]/;

interface Declaration {
  property: string;
  line: number;
}

interface Selector {
  text: string;
  line: number;
}

/** 扁平化后的一条样式规则：选择器列表 + 自身声明，行号指向选择器原文。 */
interface Rule {
  selectors: Selector[];
  declarations: Declaration[];
  line: number;
}

interface BlockNode {
  kind: "style" | "at";
  prelude: string;
  line: number;
  declarations: Declaration[];
  children: BlockNode[];
}

function countNewlines(text: string): number {
  let count = 0;
  for (let i = 0; i < text.length; i += 1) if (text[i] === "\n") count += 1;
  return count;
}

/** 下标 → 1 基行号。先建行首表，再二分，避免每处报错都从文件头数一遍。 */
function lineLookup(text: string): (index: number) => number {
  const starts = [0];
  for (let i = 0; i < text.length; i += 1) {
    if (text[i] === "\n") starts.push(i + 1);
  }
  return (index) => {
    let lo = 0;
    let hi = starts.length - 1;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (starts[mid] <= index) lo = mid;
      else hi = mid - 1;
    }
    return lo + 1;
  };
}

/** 跳过一段 `/* … *\/` 注释，返回其后的下标。 */
function skipComment(text: string, index: number): number {
  const close = text.indexOf("*/", index + 2);
  return close === -1 ? text.length : close + 2;
}

/** 跳过一段带引号字符串（含转义），返回收尾引号之后的下标。 */
function skipString(text: string, index: number): number {
  const quote = text[index];
  let i = index + 1;
  while (i < text.length) {
    if (text[i] === "\\") {
      i += 2;
      continue;
    }
    if (text[i] === quote) return i + 1;
    i += 1;
  }
  return text.length;
}

/** 跳过空白与注释，返回下一个有效字符下标。 */
function skipTrivia(text: string, from: number, end: number): number {
  let i = from;
  while (i < end) {
    if (text[i] === "/" && text[i + 1] === "*") {
      i = skipComment(text, i);
      continue;
    }
    if (/\s/.test(text[i])) {
      i += 1;
      continue;
    }
    break;
  }
  return i;
}

/**
 * 找当前层的结构符：`{` / `;` / `}`。
 * 括号（含 `var()`、`url()`、`:is()`、`@supports` 的条件）与引号内部的结构符不算，
 * 这是「`var()` 和字符串里的花括号不影响分块」的实现点。
 */
function findStructural(
  text: string,
  from: number,
  end: number,
): { index: number; char: string } {
  let i = from;
  let depth = 0;
  while (i < end) {
    const ch = text[i];
    if (ch === "/" && text[i + 1] === "*") {
      i = skipComment(text, i);
      continue;
    }
    if (ch === '"' || ch === "'") {
      i = skipString(text, i);
      continue;
    }
    if (ch === "(") {
      depth += 1;
      i += 1;
      continue;
    }
    if (ch === ")") {
      depth = Math.max(0, depth - 1);
      i += 1;
      continue;
    }
    if (depth === 0 && (ch === "{" || ch === ";" || ch === "}")) {
      return { index: i, char: ch };
    }
    i += 1;
  }
  return { index: end, char: "" };
}

/** 从 `{` 出发找配对的 `}`，返回该 `}` 的下标（找不到则返回区间末尾）。 */
function findBlockEnd(text: string, openBrace: number, end: number): number {
  let i = openBrace + 1;
  let depth = 1;
  while (i < end) {
    const ch = text[i];
    if (ch === "/" && text[i + 1] === "*") {
      i = skipComment(text, i);
      continue;
    }
    if (ch === '"' || ch === "'") {
      i = skipString(text, i);
      continue;
    }
    if (ch === "{") {
      depth += 1;
      i += 1;
      continue;
    }
    if (ch === "}") {
      depth -= 1;
      if (depth === 0) return i;
      i += 1;
      continue;
    }
    i += 1;
  }
  return end;
}

/** 样式块内部：自身声明 + （CSS 嵌套时的）子规则。 */
function parseStyleBody(
  text: string,
  start: number,
  end: number,
  lineOf: (index: number) => number,
): { declarations: Declaration[]; children: BlockNode[] } {
  const declarations: Declaration[] = [];
  const children: BlockNode[] = [];
  let i = start;
  while (i < end) {
    const head = skipTrivia(text, i, end);
    if (head >= end) break;
    if (text[head] === "}") {
      i = head + 1;
      continue;
    }
    const found = findStructural(text, head, end);
    if (!found.char) break;
    if (found.char === "{") {
      // 嵌套规则：选择器在扁平化时按「父 子」拼接，声明仍归自己。
      const bodyEnd = findBlockEnd(text, found.index, end);
      const body = parseStyleBody(text, found.index + 1, bodyEnd, lineOf);
      children.push({
        kind: text[head] === "@" ? "at" : "style",
        prelude: text.slice(head, found.index).trim(),
        line: lineOf(head),
        declarations: body.declarations,
        children: body.children,
      });
      i = bodyEnd + 1;
      continue;
    }
    const statement = text.slice(head, found.index).trim();
    const colon = statement.indexOf(":");
    if (colon > 0) {
      declarations.push({
        property: statement.slice(0, colon).trim().toLowerCase(),
        line: lineOf(head),
      });
    }
    i = found.index + 1;
  }
  return { declarations, children };
}

/** 样式表层：逐块收集样式规则与 at 规则（`@media` / `@supports` 递归进入）。 */
function parseBlocks(
  text: string,
  start: number,
  end: number,
  lineOf: (index: number) => number,
): BlockNode[] {
  const nodes: BlockNode[] = [];
  let i = start;
  while (i < end) {
    const head = skipTrivia(text, i, end);
    if (head >= end) break;
    if (text[head] === "}") {
      i = head + 1;
      continue;
    }
    const found = findStructural(text, head, end);
    if (!found.char) break;
    if (found.char !== "{") {
      // `@import …;` 之类的顶层语句，直接跳过。
      i = found.index + 1;
      continue;
    }
    const bodyEnd = findBlockEnd(text, found.index, end);
    const prelude = text.slice(head, found.index).trim();
    const line = lineOf(head);
    if (text[head] === "@") {
      // at 规则的前置条件（例如 `@supports ((backdrop-filter: …))`）只影响嵌套上下文，
      // 不能被当成声明去检查——这是扫描器必须区分 prelude 与 body 的原因。
      nodes.push({
        kind: "at",
        prelude,
        line,
        declarations: [],
        children: parseBlocks(text, found.index + 1, bodyEnd, lineOf),
      });
    } else {
      const body = parseStyleBody(text, found.index + 1, bodyEnd, lineOf);
      nodes.push({
        kind: "style",
        prelude,
        line,
        declarations: body.declarations,
        children: body.children,
      });
    }
    i = bodyEnd + 1;
  }
  return nodes;
}

/**
 * 逗号列表拆分：只在顶层逗号处切，`:is(a, b, [role="button"])` 内部的逗号不切。
 * 每项带回「相对规则首行的偏移」，用来给出准确行号。
 */
function splitSelectorList(
  prelude: string,
): { text: string; lineOffset: number }[] {
  const items: { text: string; lineOffset: number }[] = [];
  let depth = 0;
  let start = 0;
  let newlines = 0;
  const flush = (endIndex: number) => {
    const raw = prelude.slice(start, endIndex);
    const leading = raw.length - raw.trimStart().length;
    if (raw.trim()) {
      items.push({
        text: raw.trim().replace(/\s+/g, " "),
        lineOffset: newlines + countNewlines(raw.slice(0, leading)),
      });
    }
    newlines += countNewlines(raw);
    start = endIndex + 1;
  };
  for (let i = 0; i < prelude.length; i += 1) {
    const ch = prelude[i];
    if (ch === "/" && prelude[i + 1] === "*") {
      i = skipComment(prelude, i) - 1;
      continue;
    }
    if (ch === '"' || ch === "'") {
      i = skipString(prelude, i) - 1;
      continue;
    }
    if (ch === "(" || ch === "[") depth += 1;
    else if (ch === ")" || ch === "]") depth = Math.max(0, depth - 1);
    else if (ch === "," && depth === 0) flush(i);
  }
  flush(prelude.length);
  return items;
}

/** 扫描区间 → 扁平的规则列表（at 规则的前置条件并入上下文，不单独成规则）。 */
function collectRules(text: string, start: number, end: number): Rule[] {
  const lineOf = lineLookup(text);
  const nodes = parseBlocks(text, start, end, lineOf);
  const rules: Rule[] = [];
  const walk = (list: BlockNode[], parents: string[]) => {
    for (const node of list) {
      if (node.kind === "at") {
        walk(node.children, parents);
        continue;
      }
      const selectors = splitSelectorList(node.prelude).map((item) => ({
        text: parents.length
          ? parents.map((parent) => `${parent} ${item.text}`).join(", ")
          : item.text,
        line: node.line + item.lineOffset,
      }));
      rules.push({
        selectors,
        declarations: node.declarations,
        line: node.line,
      });
      walk(
        node.children,
        selectors.map((selector) => selector.text),
      );
    }
  };
  walk(nodes, []);
  return rules;
}

function blurDeclarations(rule: Rule): Declaration[] {
  return rule.declarations.filter(
    (declaration) =>
      declaration.property === "backdrop-filter" ||
      declaration.property === "-webkit-backdrop-filter",
  );
}

function violation(file: string, selector: Selector, why: string): string {
  return `${file}:${selector.line} 选择器「${selector.text}」${why}`;
}

describe("liquid glass scope", () => {
  it('glass.css 中每条 backdrop-filter 都落在 [data-glass="on"] 内', () => {
    // 守的是最核心的一点：关闭玻璃后不能残留模糊。没有 `data-glass` 属性时
    // 任何 `[data-glass="on"]` 都不匹配，所以只要声明被它包住就是安全的；
    // 反过来说，一条裸的 `backdrop-filter` 会让关玻璃后的页面与接入前不一致。
    const text = readFileSync(GLASS_CSS_PATH, "utf8");
    const rules = collectRules(text, 0, text.length);
    const blurRules = rules.filter((rule) => blurDeclarations(rule).length > 0);
    // 扫描器自检：一条都找不到说明分块坏了，后面的断言会「空转变绿」。
    expect(blurRules.length).toBeGreaterThanOrEqual(10);

    const offenders: string[] = [];
    for (const rule of blurRules) {
      for (const selector of rule.selectors) {
        if (GLASS_ON.test(selector.text)) continue;
        offenders.push(
          violation(
            GLASS_CSS,
            selector,
            '声明了 backdrop-filter 但不在 [data-glass="on"] 内',
          ),
        );
      }
    }
    expect(offenders).toEqual([]);
  });

  it("mobile.css 的 Liquid glass 段同样不泄漏 backdrop-filter", () => {
    const text = readFileSync(MOBILE_CSS_PATH, "utf8");
    const marker = text.indexOf("Liquid glass（手机端）");
    expect(marker).toBeGreaterThan(-1);

    // 只扫「Liquid glass」这一段的注释头到文件末尾：此前的 mobile.css 有 4 处
    // 接入玻璃前就存在的 backdrop-filter（顶栏 / 弹层等原有材质），不在本契约范围，
    // 也不能被误判为违规。
    const start = Math.max(text.lastIndexOf("/*", marker), 0);
    const rules = collectRules(text, start, text.length);
    const blurRules = rules.filter((rule) => blurDeclarations(rule).length > 0);
    expect(blurRules.length).toBeGreaterThanOrEqual(10);

    const offenders: string[] = [];
    for (const rule of blurRules) {
      for (const selector of rule.selectors) {
        if (GLASS_ON.test(selector.text)) continue;
        offenders.push(
          violation(
            MOBILE_CSS,
            selector,
            '声明了 backdrop-filter 但不在 [data-glass="on"] 内',
          ),
        );
      }
    }
    expect(offenders).toEqual([]);
  });

  it('fn-glass-surface / bar / field 只以 [data-glass="on"] 作用域出现', () => {
    // 三个工具类是全站铺玻璃的入口。只要有一条裸的全局定义（哪怕没有 blur），
    // 关玻璃后就会出现一块与接入前不同的底色/描边；所以这里不限于 blur 声明，
    // 而是检查「选择器里出现该工具类」的所有规则。
    const text = readFileSync(GLASS_CSS_PATH, "utf8");
    const rules = collectRules(text, 0, text.length);
    const utility = /\.fn-glass-(surface|bar|field)\b/;
    const utilityRules = rules.filter((rule) =>
      rule.selectors.some((selector) => utility.test(selector.text)),
    );
    expect(utilityRules.length).toBeGreaterThanOrEqual(4);

    const offenders: string[] = [];
    for (const rule of utilityRules) {
      for (const selector of rule.selectors) {
        if (GLASS_ON.test(selector.text)) continue;
        offenders.push(
          violation(GLASS_CSS, selector, "是裸的全局定义，关闭玻璃后仍会生效"),
        );
      }
    }
    expect(offenders).toEqual([]);
  });

  it("桌面全局按钮玻璃规则排除移动端 m- 类名", () => {
    // 桌面这条规则会给所有 <button> 叠一层玻璃；移动端按钮（`.m-btn` 等）由
    // mobile.css 自己管。缺一条 :not 就会出现两套规则同时染色：移动端按钮既被
    // 桌面规则刷成工具条玻璃、又被自己的规则染色，最终底色与投影都不对。
    const text = readFileSync(GLASS_CSS_PATH, "utf8");
    const rules = collectRules(text, 0, text.length);
    const buttonRules = rules.filter(
      (rule) =>
        blurDeclarations(rule).length > 0 &&
        rule.selectors.some((selector) =>
          /button\s*:where\(/.test(selector.text),
        ),
    );
    expect(buttonRules.length).toBeGreaterThanOrEqual(1);

    const offenders: string[] = [];
    for (const rule of buttonRules) {
      for (const selector of rule.selectors) {
        const missing: string[] = [];
        if (!M_CLASS_PREFIX.test(selector.text))
          missing.push(':not([class^="m-"])');
        if (!M_CLASS_INLINE.test(selector.text))
          missing.push(':not([class*=" m-"])');
        if (missing.length === 0) continue;
        offenders.push(
          violation(GLASS_CSS, selector, `缺少 ${missing.join(" 与 ")}`),
        );
      }
    }
    expect(offenders).toEqual([]);
  });
});
