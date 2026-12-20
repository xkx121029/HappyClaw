import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Sparkles } from "lucide-react";
import { skillsApi } from "@/api/resources";
import { Empty, Skeleton, Switch, toast } from "@/ui";

interface AgentSkill {
  slug: string;
  name: string;
  description?: string;
  enabled?: boolean;
}

export function SkillsPanel({ agentId }: { agentId: string }) {
  const { t } = useTranslation();
  const [skills, setSkills] = useState<AgentSkill[]>([]);
  const [loading, setLoading] = useState(true);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setSkills(await skillsApi.agentSkills(agentId));
    } finally {
      setLoading(false);
    }
  }, [agentId]);

  useEffect(() => {
    void load();
  }, [load]);

  if (loading) return <Skeleton height={160} />;
  if (skills.length === 0) {
    return <Empty icon={<Sparkles size={18} />} title={t("personalization.skillsEmpty")} />;
  }

  return (
    <div className="hc-list">
      {skills.map((skill) => (
        <div className="hc-list-row" key={skill.slug}>
          <div className="hc-grow" style={{ minWidth: 0 }}>
            <div>{skill.name}</div>
            <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
              {skill.slug}
              {skill.description ? ` · ${skill.description}` : ""}
            </div>
          </div>
          <Switch
            label={skill.name}
            checked={Boolean(skill.enabled)}
            onChange={(checked) => {
              void skillsApi
                .toggleAgentSkill(agentId, skill.slug, checked)
                .then(() =>
                  setSkills((prev) =>
                    prev.map((row) =>
                      row.slug === skill.slug ? { ...row, enabled: checked } : row,
                    ),
                  ),
                )
                .catch((error: unknown) =>
                  toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                );
            }}
          />
        </div>
      ))}
    </div>
  );
}
