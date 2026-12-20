import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { RefreshCw } from "lucide-react";
import { applyUpdate, UPDATE_READY_EVENT } from "@/lib/sw";
import { Button } from "@/ui";

/** Bottom banner shown when a new service worker is waiting. */
export function UpdatePrompt() {
  const { t } = useTranslation();
  const [ready, setReady] = useState(false);

  useEffect(() => {
    const onReady = () => setReady(true);
    window.addEventListener(UPDATE_READY_EVENT, onReady);
    return () => window.removeEventListener(UPDATE_READY_EVENT, onReady);
  }, []);

  if (!ready) return null;

  return (
    <div className="hc-update-prompt" role="status" aria-live="polite">
      <span>{t("shell.updateReady")}</span>
      <Button size="sm" variant="primary" icon={<RefreshCw size={12} />} onClick={() => void applyUpdate()}>
        {t("shell.updateNow")}
      </Button>
    </div>
  );
}
