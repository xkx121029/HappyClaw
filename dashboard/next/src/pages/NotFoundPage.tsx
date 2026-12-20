import { useNavigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Compass } from "lucide-react";
import { Button, Empty } from "@/ui";

export default function NotFoundPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  return (
    <div className="hc-page" style={{ display: "flex", justifyContent: "center", paddingTop: 80 }}>
      <Empty
        icon={<Compass size={22} />}
        title={t("errors.notFound")}
        description={t("errors.notFoundDesc")}
        action={
          <Button variant="primary" onClick={() => navigate("/home")}>
            {t("errors.goHome")}
          </Button>
        }
      />
    </div>
  );
}
