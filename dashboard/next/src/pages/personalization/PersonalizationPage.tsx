import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router-dom";
import {
  Bot,
  Brain,
  Notebook,
  Puzzle,
  Smile,
  Sparkles,
  Waypoints,
  Wrench,
} from "lucide-react";
import { PageHeader } from "@/components/PageHeader";
import { SectionCard } from "@/components/SectionCard";
import { Empty, Tabs } from "@/ui";
import { usePathTabs } from "@/hooks/usePathTabs";
import { PluginSurfaceSlot } from "@/plugins/surfaces";
import { useActiveAgent, useAgents } from "@/stores/agents";
import { SkillsPanel } from "./SkillsPanel";
import { ToolsPanel } from "./ToolsPanel";
import { PluginsPanel } from "./PluginsPanel";
import { SubagentsPanel } from "./SubagentsPanel";
import { MbtiPanel } from "./MbtiPanel";
import { BaoPanel } from "./BaoPanel";
import { MemoryPanel } from "./MemoryPanel";
import { ChannelsPanel } from "./ChannelsPanel";

const TABS = [
  "skills",
  "subagents",
  "tools",
  "plugins",
  "mbti",
  "bao",
  "memory",
  "channels",
] as const;

type TabKey = (typeof TABS)[number];

export default function PersonalizationPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { activeId } = useAgents();
  const activeAgent = useActiveAgent();
  const { activeTab, handleTabChange } = usePathTabs<TabKey>({
    basePath: "/personalization",
    tabs: TABS,
    defaultTab: "skills",
    storageKey: "hc:personalization:tab",
  });

  const renderPanel = () => {
    if (!activeId) {
      return (
        <Empty
          icon={<Sparkles size={18} />}
          title={t("shell.noAgents")}
          description={t("shell.noAgentsDesc")}
          action={
            <button type="button" className="hc-btn hc-btn--primary" onClick={() => navigate("/experts")}>
              {t("shell.goExperts")}
            </button>
          }
        />
      );
    }
    switch (activeTab) {
      case "skills":
        return <SkillsPanel agentId={activeId} />;
      case "tools":
        return <ToolsPanel agentId={activeId} />;
      case "plugins":
        return <PluginsPanel agentId={activeId} />;
      case "subagents":
        return <SubagentsPanel agentId={activeId} />;
      case "mbti":
        return <MbtiPanel agentId={activeId} />;
      case "bao":
        return <BaoPanel />;
      case "memory":
        return <MemoryPanel agentId={activeId} />;
      case "channels":
        return <ChannelsPanel agentId={activeId} />;
      default:
        return null;
    }
  };

  return (
    <div className="hc-page">
      <PageHeader
        title={t("personalization.title")}
        description={
          activeAgent
            ? `${t("personalization.subtitle")} · ${activeAgent.name}`
            : t("personalization.subtitle")
        }
      />

      <Tabs
        ariaLabel={t("personalization.title")}
        value={activeTab}
        onChange={(value) => handleTabChange(value as TabKey)}
        items={[
          { key: "skills", label: t("personalization.tabs.skills"), icon: <Sparkles size={14} /> },
          { key: "subagents", label: t("personalization.tabs.subagents"), icon: <Bot size={14} /> },
          { key: "tools", label: t("personalization.tabs.tools"), icon: <Wrench size={14} /> },
          { key: "plugins", label: t("personalization.tabs.plugins"), icon: <Puzzle size={14} /> },
          { key: "mbti", label: t("personalization.tabs.mbti"), icon: <Brain size={14} /> },
          { key: "bao", label: t("personalization.tabs.bao"), icon: <Smile size={14} /> },
          { key: "memory", label: t("personalization.tabs.memory"), icon: <Notebook size={14} /> },
          { key: "channels", label: t("personalization.tabs.channels"), icon: <Waypoints size={14} /> },
        ]}
      />

      <PluginSurfaceSlot slot="settings.section" context={{ agentId: activeId }} />

      <div style={{ marginTop: "var(--hc-sp-md)" }}>
        <SectionCard title={t(`personalization.tabs.${activeTab}`)}>{renderPanel()}</SectionCard>
      </div>
    </div>
  );
}
