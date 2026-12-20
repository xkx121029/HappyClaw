import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { FileText, Folder, RefreshCw, Save } from "lucide-react";
import { workspaceApi, type FileNode } from "@/api/workspace";
import { Button, Empty, Skeleton, Tag, Textarea, toast } from "@/ui";
import { useActiveAgent, useAgents } from "@/stores/agents";

export default function SoloPage() {
  const { t } = useTranslation();
  const { activeId } = useAgents();
  const activeAgent = useActiveAgent();
  const [nodes, setNodes] = useState<FileNode[]>([]);
  const [loading, setLoading] = useState(false);
  const [activePath, setActivePath] = useState<string | null>(null);
  const [content, setContent] = useState("");
  const [dirty, setDirty] = useState(false);
  const [saving, setSaving] = useState(false);

  const loadTree = useCallback(async () => {
    if (!activeId) return;
    setLoading(true);
    try {
      setNodes(await workspaceApi.tree(activeId, "."));
    } catch {
      setNodes([]);
    } finally {
      setLoading(false);
    }
  }, [activeId]);

  useEffect(() => {
    void loadTree();
  }, [loadTree]);

  const openFile = async (node: FileNode) => {
    if (!activeId || node.type !== "file") return;
    try {
      const file = await workspaceApi.readFile(activeId, node.path);
      setActivePath(node.path);
      setContent(file.content);
      setDirty(false);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.loadFailed"));
    }
  };

  const save = async () => {
    if (!activeId || !activePath) return;
    setSaving(true);
    try {
      await workspaceApi.saveFile(activeId, activePath, content);
      setDirty(false);
      toast.success(t("solo.saved"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div style={{ display: "grid", gridTemplateColumns: "260px minmax(0, 1fr)", height: "100%" }}>
      <aside
        style={{
          display: "flex",
          flexDirection: "column",
          minHeight: 0,
          borderRight: "1px solid var(--hc-border-1)",
          background: "var(--hc-bg-surface)",
        }}
      >
        <div className="hc-row-between" style={{ padding: 12, borderBottom: "1px solid var(--hc-border-1)" }}>
          <span className="hc-section-title">{t("solo.files")}</span>
          <Button size="sm" variant="ghost" icon={<RefreshCw size={12} />} onClick={() => void loadTree()}>
            {t("common.refresh")}
          </Button>
        </div>
        <div style={{ flex: 1, minHeight: 0, overflow: "auto", padding: 8 }}>
          {loading ? (
            <Skeleton height={120} />
          ) : nodes.length === 0 ? (
            <Empty title={t("solo.noFiles")} />
          ) : (
            nodes.map((node) => (
              <button
                key={node.path}
                type="button"
                className="hc-nav-item"
                aria-current={activePath === node.path ? "page" : undefined}
                onClick={() => void openFile(node)}
                style={{ height: 30 }}
              >
                <span className="hc-nav-item__icon">
                  {node.type === "dir" ? <Folder size={14} /> : <FileText size={14} />}
                </span>
                <span className="hc-nav-item__label">{node.name}</span>
              </button>
            ))
          )}
        </div>
      </aside>

      <section style={{ display: "flex", flexDirection: "column", minWidth: 0, minHeight: 0 }}>
        <div
          className="hc-row-between"
          style={{ padding: "8px 12px", borderBottom: "1px solid var(--hc-border-1)", background: "var(--hc-bg-surface)" }}
        >
          <div className="hc-row">
            <span className="hc-mono" style={{ fontSize: "var(--hc-fs-xs)" }}>
              {activePath || t("solo.selectFile")}
            </span>
            {dirty ? <Tag tone="warning">{t("solo.unsaved")}</Tag> : null}
          </div>
          <div className="hc-row">
            <span style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
              {activeAgent?.name}
            </span>
            <Button
              size="sm"
              variant="primary"
              icon={<Save size={12} />}
              loading={saving}
              disabled={!activePath || !dirty}
              onClick={() => void save()}
            >
              {t("solo.save")}
            </Button>
          </div>
        </div>
        <div style={{ flex: 1, minHeight: 0, padding: 12 }}>
          {activePath ? (
            <Textarea
              value={content}
              onChange={(event) => {
                setContent(event.target.value);
                setDirty(true);
              }}
              aria-label={t("solo.editor")}
              style={{
                height: "100%",
                minHeight: 0,
                resize: "none",
                fontFamily: "var(--hc-font-mono)",
                fontSize: "var(--hc-fs-xs)",
                lineHeight: 1.6,
              }}
            />
          ) : (
            <Empty icon={<FileText size={20} />} title={t("solo.selectFile")} />
          )}
        </div>
      </section>
    </div>
  );
}
