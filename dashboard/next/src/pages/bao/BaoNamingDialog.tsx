import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import "./naming.css";
import { Mascot } from "@/components/mascot";
import { Button, Input, Modal } from "@/ui";
import { useBao } from "./BaoContext";

interface BaoNamingDialogProps {
  open: boolean;
  initialName?: string;
  firstRun?: boolean;
  onCancel: () => void;
  onSubmit: (name: string) => void;
}

/** First-run naming (and later renaming): one mascot, one field, no wizard. */
export default function BaoNamingDialog({
  open,
  initialName = "",
  firstRun = false,
  onCancel,
  onSubmit,
}: BaoNamingDialogProps) {
  const { t } = useTranslation();
  const { appearance } = useBao();
  const [value, setValue] = useState(initialName);
  const trimmed = value.trim();

  useEffect(() => {
    if (open) setValue(initialName);
  }, [open, initialName]);

  return (
    <Modal
      open={open}
      onClose={onCancel}
      size="sm"
      title={t(
        firstRun ? "bao.identity.dialogTitle" : "bao.identity.renameTitle",
      )}
      closeOnOverlay={false}
      footer={
        <div className="hc-bao-naming-actions">
          <Button onClick={onCancel}>{t("common.cancel")}</Button>
          <Button
            variant="primary"
            disabled={trimmed.length === 0}
            onClick={() => onSubmit(trimmed)}
          >
            {t("bao.identity.confirm")}
          </Button>
        </div>
      }
    >
      <div className="hc-bao-naming-body">
        <Mascot
          size={72}
          {...appearance}
          state={firstRun ? "curious" : "happy"}
          surface="var(--hc-bg-raised)"
        />
        <p className="hc-bao-naming-hint">{t("bao.identity.dialogHint")}</p>
        <Input
          autoFocus
          maxLength={12}
          value={value}
          onChange={(event) => setValue(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && trimmed) onSubmit(trimmed);
          }}
          placeholder={t("bao.identity.namePlaceholder")}
          aria-label={t("bao.identity.dialogTitle")}
        />
        <span className="hc-bao-naming-limit">{t("bao.identity.limit")}</span>
      </div>
    </Modal>
  );
}
