import { ConfigProvider } from "antd";
import zhCN from "antd/locale/zh_CN";
import enUS from "antd/locale/en_US";
import dayjs from "dayjs";
import "dayjs/locale/zh-cn";
import { lazy, Suspense, useEffect } from "react";
import { Routes, Route, Navigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import MainLayout from "./layouts/MainLayout";
import AuthGuard from "./components/AuthGuard";
import DesktopWindowDragBand from "./components/DesktopWindowDragBand";
import WindowsAppMenu from "./components/WindowsAppMenu";
import HappyClawSpinner from "./components/HappyClawSpinner";
import { AntdAppProvider } from "./components/AntdAppProvider";
import { popupLayer } from "./utils/overlayLayers";
import { useTheme } from "./context/ThemeContext";
import { useMotionTokens } from "./motion/MotionProvider";
import { AgentProvider } from "./context/AgentContext";
import { LayoutModeProvider } from "./context/LayoutModeContext";
import { VoiceOutputProvider } from "./context/VoiceOutputContext";
import { useIsMobile } from "./hooks/useIsMobile";
import { antdThemeConfig } from "./styles/tokens/antd";
import { radiusFactorFor } from "./styles/radiusScaleStorage";
import {
  DesktopChromeProvider,
  useDesktopChrome,
} from "./hooks/useDesktopChrome";
import { useNativeWindowChrome } from "./hooks/useNativeWindowChrome";

const SetupPage = lazy(() => import("./pages/Setup"));
const PwaUpdatePrompt = lazy(() => import("./components/PwaUpdatePrompt"));
const MobileRoutes = lazy(() =>
  import("./mobile/MobileRoutes").then((m) => ({ default: m.MobileRoutes })),
);

export default function AppShell() {
  const { isDark, palette, customColor, radiusScale, radiusCustom } =
    useTheme();
  const motion = useMotionTokens();
  const { t, i18n } = useTranslation();
  const isMobile = useIsMobile();
  const desktopChrome = useDesktopChrome();
  // Native window buttons follow the app theme. Linux draws square ones.
  useNativeWindowChrome();

  // Make antd built-ins (Popconfirm OK/Cancel, Modal default footer, Empty,
  // Pagination, DatePicker, Table… ) follow the current UI language.
  // DatePicker month/weekday labels come from dayjs — keep it in sync too.
  const isZh = i18n.language?.toLowerCase().startsWith("zh") ?? false;
  const antdLocale = isZh ? zhCN : enUS;
  dayjs.locale(isZh ? "zh-cn" : "en");

  // Set document title based on current language
  useEffect(() => {
    document.title = t("app.pageTitle");
  }, [t]);

  // One type/space/radius/motion scale for every antd surface. Values come
  // from the shared token tables so the CSS custom properties and antd can
  // never drift apart again.
  const themeConfig = antdThemeConfig({
    isDark,
    isMobile,
    palette,
    customColor,
    radiusScale: radiusFactorFor(radiusScale, radiusCustom),
    motion: {
      reduced: motion.reduced,
      fast: motion.duration.fast,
      base: motion.duration.base,
      slow: motion.duration.slow,
      enterEase: motion.enterEase,
    },
  });

  return (
    <ConfigProvider
      theme={themeConfig}
      prefixCls="happyclaw"
      locale={antdLocale}
      getPopupContainer={popupLayer}
      spin={{ indicator: <HappyClawSpinner /> }}
    >
      <AntdAppProvider>
        <DesktopChromeProvider value={desktopChrome}>
          <Suspense fallback={null}>
            <PwaUpdatePrompt />
          </Suspense>
          {/* 单人本机模式：登录 / 邀请入口已移除，旧书签直接回主页。
              首次使用的服务端初始化向导仍保留在 /setup。 */}
          <Suspense fallback={null}>
            <DesktopWindowDragBand />
            <WindowsAppMenu />
          </Suspense>
          <Routes>
            <Route path="/login" element={<Navigate to="/chat" replace />} />
            <Route path="/login/*" element={<Navigate to="/chat" replace />} />
            <Route path="/invite" element={<Navigate to="/chat" replace />} />
            <Route
              path="/setup"
              element={
                <Suspense fallback={null}>
                  <SetupPage />
                </Suspense>
              }
            />
            <Route
              path="/*"
              element={
                <AuthGuard>
                  <AgentProvider>
                    <LayoutModeProvider>
                      <VoiceOutputProvider>
                        {isMobile ? (
                          <Suspense fallback={null}>
                            <MobileRoutes />
                          </Suspense>
                        ) : (
                          <MainLayout />
                        )}
                      </VoiceOutputProvider>
                    </LayoutModeProvider>
                  </AgentProvider>
                </AuthGuard>
              }
            />
          </Routes>
        </DesktopChromeProvider>
      </AntdAppProvider>
    </ConfigProvider>
  );
}
