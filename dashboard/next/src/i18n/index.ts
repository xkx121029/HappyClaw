import i18n from "i18next";
import { initReactI18next } from "react-i18next";
import { en } from "./en";
import { zh } from "./zh";

const LOCALE_KEY = "hc.locale";

export type Locale = "zh" | "en";

export function resolveLocale(): Locale {
  try {
    const stored = localStorage.getItem(LOCALE_KEY);
    if (stored === "zh" || stored === "en") return stored;
  } catch {
    /* storage blocked — fall through to the browser language */
  }
  const lang = (navigator.language || "").toLowerCase();
  return lang.startsWith("en") ? "en" : "zh";
}

function applyDocumentLang(locale: string): void {
  document.documentElement.lang = locale === "en" ? "en" : "zh-CN";
}

export async function initI18n(): Promise<void> {
  const lng = resolveLocale();
  await i18n.use(initReactI18next).init({
    resources: {
      zh: { translation: zh },
      en: { translation: en },
    },
    lng,
    fallbackLng: "zh",
    interpolation: { escapeValue: false },
    react: { useSuspense: false },
  });
  applyDocumentLang(lng);
  i18n.on("languageChanged", (next) => {
    try {
      localStorage.setItem(LOCALE_KEY, next);
    } catch {
      /* ignore */
    }
    applyDocumentLang(next);
  });
}

export function setLocale(locale: Locale): void {
  void i18n.changeLanguage(locale);
}

export function currentLocale(): Locale {
  return i18n.language === "en" ? "en" : "zh";
}

export default i18n;
