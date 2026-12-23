import { BrowserRouter } from "react-router-dom";
import { ErrorBoundary } from "@/app/ErrorBoundary";
import { AppShell } from "@/app/AppShell";
import { BaoProvider } from "@/pages/bao/BaoContext";
import { ToastViewport } from "@/ui";

export default function App() {
  return (
    <ErrorBoundary>
      <BrowserRouter>
        <BaoProvider>
          <AppShell />
        </BaoProvider>
      </BrowserRouter>
      <ToastViewport />
    </ErrorBoundary>
  );
}
