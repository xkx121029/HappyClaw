import { BrowserRouter } from "react-router-dom";
import { ErrorBoundary } from "@/app/ErrorBoundary";
import { AppShell } from "@/app/AppShell";
import { ToastViewport } from "@/ui";

export default function App() {
  return (
    <ErrorBoundary>
      <BrowserRouter>
        <AppShell />
      </BrowserRouter>
      <ToastViewport />
    </ErrorBoundary>
  );
}
