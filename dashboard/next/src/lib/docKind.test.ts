import { describe, expect, it } from "vitest";
import { getDocKind, getEditableDocLanguage, isEditableDoc } from "./docKind";

describe("getDocKind", () => {
  it("classifies PDF", () => {
    expect(getDocKind("report.pdf")).toBe("pdf");
    expect(getDocKind("/a/b/REPORT.PDF")).toBe("pdf");
  });

  it("classifies OOXML Word as word and legacy doc as doc", () => {
    expect(getDocKind("notes.docx")).toBe("word");
    expect(getDocKind("notes.doc")).toBe("doc");
  });

  it("classifies all spreadsheet extensions as excel", () => {
    expect(getDocKind("sheet.xlsx")).toBe("excel");
    expect(getDocKind("sheet.xls")).toBe("excel");
    expect(getDocKind("sheet.xlsm")).toBe("excel");
  });

  it("classifies PowerPoint formats", () => {
    expect(getDocKind("deck.pptx")).toBe("pptx");
    expect(getDocKind("deck.ppt")).toBe("ppt");
  });

  it("returns null for unsupported or extensionless files", () => {
    expect(getDocKind("image.png")).toBeNull();
    expect(getDocKind("archive.zip")).toBeNull();
    expect(getDocKind("README")).toBeNull();
    expect(getDocKind("")).toBeNull();
  });
});

describe("editable docs", () => {
  it("marks only registered extensions editable", () => {
    expect(isEditableDoc("notes.docx")).toBe(true);
    expect(isEditableDoc("notes.DOCX")).toBe(true);
    expect(isEditableDoc("notes.doc")).toBe(false);
    expect(isEditableDoc("sheet.xlsx")).toBe(false);
  });

  it("maps editable docs to their Monaco language", () => {
    expect(getEditableDocLanguage("notes.docx")).toBe("markdown");
    expect(getEditableDocLanguage("notes.DOCX")).toBe("markdown");
  });

  it("returns null for non-editable docs", () => {
    expect(getEditableDocLanguage("notes.doc")).toBeNull();
    expect(getEditableDocLanguage("sheet.xlsx")).toBeNull();
  });
});
