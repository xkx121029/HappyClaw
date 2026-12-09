import { createGlobalStyle } from "antd-style";
import { lazy, Suspense } from "react";
import { BrowserRouter } from "react-router-dom";
import { routerBasename } from "./utils/publicUrl";
import GlobalErrorBoundary from "./components/ErrorBoundary";
import { ThemeProvider } from "./context/ThemeContext";
import { MotionProvider } from "./motion/MotionProvider";
import { GlassSettingsProvider } from "./components/GlassLens";
import "./styles/theme-vars.css";
import "./styles/glass.css";
import "./styles/layout.css";
import "./styles/form-override.css";
import "./styles/spin-override.css";
import "./motion/motion.css";

// Heavy shell (antd ConfigProvider, routes, layout) loads after the light
// providers are mounted so the first paint does not wait for every route chunk.
const AppShell = lazy(() => import("./AppShell"));

const GlobalStyle = createGlobalStyle`
* {
  margin: 0;
  box-sizing: border-box;
}
`;

export default function App() {
  return (
    // `useTransitions` off: with router transitions on, React keeps the old
    // page mounted while a lazy route chunk downloads and never renders the
    // Suspense fallback, so a nav click looks like it did nothing.
    <BrowserRouter basename={routerBasename()} useTransitions={false}>
      <GlobalErrorBoundary>
        <GlobalStyle />
        <ThemeProvider>
          <MotionProvider>
            {/* 玻璃设置只影响视觉，包在最外层，弹层与预览页都能读到同一份参数。 */}
            <GlassSettingsProvider>
              <Suspense fallback={null}>
                <AppShell />
              </Suspense>
            </GlassSettingsProvider>
          </MotionProvider>
        </ThemeProvider>
      </GlobalErrorBoundary>
    </BrowserRouter>
  );
}
