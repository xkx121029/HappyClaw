import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { BookOpen, FileText, Plus, RefreshCw, Trash2, Upload } from "lucide-react";
import { knowledgeApi } from "@/api/resources";
import type { KnowledgeBase, KnowledgeDocument } from "@/api/types";
import { PageHeader } from "@/components/PageHeader";
import {
  Button,
  ConfirmDialog,
  Drawer,
  Empty,
  Field,
  IconButton,
  Input,
  Modal,
  Skeleton,
  Tag,
  Textarea,
  toast,
} from "@/ui";
import { formatBytes, formatRelative } from "@/lib/format";

export default function KnowledgePage() {
  const { t } = useTranslation();
  const [bases, setBases] = useState<KnowledgeBase[]>([]);
  const [loading, setLoading] = useState(true);
  const [createOpen, setCreateOpen] = useState(false);
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [busy, setBusy] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<KnowledgeBase | null>(null);
  const [activeKb, setActiveKb] = useState<KnowledgeBase | null>(null);
  const [documents, setDocuments] = useState<KnowledgeDocument[]>([]);
  const [docsLoading, setDocsLoading] = useState(false);
  const fileRef = useRef<HTMLInputElement>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setBases(await knowledgeApi.list());
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.loadFailed"));
      setBases([]);
    } finally {
      setLoading(false);
    }
  }, [t]);

  useEffect(() => {
    void load();
  }, [load]);

  const loadDocuments = useCallback(async (kb: KnowledgeBase) => {
    setDocsLoading(true);
    try {
      setDocuments(await knowledgeApi.documents(kb.kb_id));
    } catch {
      setDocuments([]);
    } finally {
      setDocsLoading(false);
    }
  }, []);

  const create = async () => {
    if (!name.trim()) return;
    setBusy(true);
    try {
      await knowledgeApi.create({ name: name.trim(), description: description.trim() || undefined });
      setCreateOpen(false);
      setName("");
      setDescription("");
      await load();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    if (!deleteTarget) return;
    setBusy(true);
    try {
      await knowledgeApi.remove(deleteTarget.kb_id);
      setDeleteTarget(null);
      await load();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  const upload = async (file: File | undefined) => {
    if (!file || !activeKb) return;
    try {
      await knowledgeApi.uploadDocument(activeKb.kb_id, file);
      await loadDocuments(activeKb);
      toast.success(t("common.success"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      if (fileRef.current) fileRef.current.value = "";
    }
  };

  return (
    <div className="hc-page">
      <PageHeader
        title={t("resources.knowledge")}
        description={t("resources.subtitle")}
        actions={
          <Button variant="primary" icon={<Plus size={15} />} onClick={() => setCreateOpen(true)}>
            {t("resources.createKb")}
          </Button>
        }
      />

      {loading ? (
        <div className="hc-grid hc-grid--auto">
          <Skeleton height={120} />
          <Skeleton height={120} />
        </div>
      ) : bases.length === 0 ? (
        <Empty
          icon={<BookOpen size={20} />}
          title={t("resources.knowledgeEmpty")}
          description={t("resources.knowledgeEmptyDesc")}
          action={
            <Button variant="primary" onClick={() => setCreateOpen(true)}>
              {t("resources.createKb")}
            </Button>
          }
        />
      ) : (
        <div className="hc-grid hc-grid--auto">
          {bases.map((kb) => (
            <article
              className="hc-card hc-card--pad hc-card--hover"
              key={kb.kb_id}
              onClick={() => {
                setActiveKb(kb);
                void loadDocuments(kb);
              }}
              role="button"
              tabIndex={0}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  setActiveKb(kb);
                  void loadDocuments(kb);
                }
              }}
            >
              <div className="hc-row-between">
                <div className="hc-row">
                  <span className="hc-empty__icon" style={{ width: 32, height: 32 }}>
                    <BookOpen size={16} />
                  </span>
                  <div>
                    <div style={{ fontWeight: "var(--hc-fw-medium)" }}>{kb.name}</div>
                    <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                      {kb.document_count ?? 0} {t("resources.documents")}
                    </div>
                  </div>
                </div>
                <IconButton
                  label={t("common.delete")}
                  size="sm"
                  icon={<Trash2 size={13} />}
                  onClick={(event) => {
                    event.stopPropagation();
                    setDeleteTarget(kb);
                  }}
                />
              </div>
              <p style={{ fontSize: "var(--hc-fs-xs)", color: "var(--hc-text-3)", marginTop: 8 }}>
                {kb.description || "—"}
              </p>
              {kb.embedding_model ? <Tag outline>{kb.embedding_model}</Tag> : null}
            </article>
          ))}
        </div>
      )}

      <Drawer
        open={Boolean(activeKb)}
        onClose={() => setActiveKb(null)}
        title={`${t("resources.documents")} · ${activeKb?.name ?? ""}`}
        wide
        footer={
          <>
            <input
              ref={fileRef}
              type="file"
              hidden
              onChange={(event) => void upload(event.target.files?.[0])}
            />
            <Button
              variant="secondary"
              icon={<Upload size={13} />}
              onClick={() => fileRef.current?.click()}
            >
              {t("resources.uploadDocument")}
            </Button>
            <Button
              variant="primary"
              icon={<RefreshCw size={13} />}
              onClick={() => {
                if (!activeKb) return;
                void knowledgeApi
                  .reindexAll(activeKb.kb_id)
                  .then(() => toast.success(t("common.success")))
                  .catch((error: unknown) =>
                    toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                  );
              }}
            >
              {t("resources.reindex")}
            </Button>
          </>
        }
      >
        {docsLoading ? (
          <Skeleton height={120} />
        ) : documents.length === 0 ? (
          <Empty icon={<FileText size={18} />} title={t("common.empty")} />
        ) : (
          <div className="hc-list">
            {documents.map((doc) => (
              <div className="hc-list-row" key={doc.doc_id}>
                <FileText size={14} style={{ color: "var(--hc-text-4)" }} />
                <div className="hc-grow" style={{ minWidth: 0 }}>
                  <div className="hc-truncate">{doc.name}</div>
                  <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                    {formatBytes(doc.size)} · {formatRelative(doc.updated_at)}
                  </div>
                </div>
                {doc.status ? <Tag tone="info">{doc.status}</Tag> : null}
                <IconButton
                  label={t("common.delete")}
                  size="sm"
                  icon={<Trash2 size={13} />}
                  onClick={() => {
                    if (!activeKb) return;
                    void knowledgeApi
                      .deleteDocument(activeKb.kb_id, doc.doc_id)
                      .then(() => loadDocuments(activeKb))
                      .catch((error: unknown) =>
                        toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                      );
                  }}
                />
              </div>
            ))}
          </div>
        )}
      </Drawer>

      <Modal
        open={createOpen}
        onClose={() => setCreateOpen(false)}
        title={t("resources.createKb")}
        footer={
          <>
            <Button variant="ghost" onClick={() => setCreateOpen(false)}>
              {t("common.cancel")}
            </Button>
            <Button variant="primary" loading={busy} onClick={() => void create()}>
              {t("common.create")}
            </Button>
          </>
        }
      >
        <div className="hc-stack">
          <Field label={t("resources.kbName")} required htmlFor="kb-name">
            <Input id="kb-name" value={name} onChange={(event) => setName(event.target.value)} autoFocus />
          </Field>
          <Field label={t("common.description")} htmlFor="kb-desc">
            <Textarea
              id="kb-desc"
              rows={3}
              value={description}
              onChange={(event) => setDescription(event.target.value)}
            />
          </Field>
        </div>
      </Modal>

      <ConfirmDialog
        open={Boolean(deleteTarget)}
        title={t("common.delete")}
        description={t("common.irreversible")}
        danger
        busy={busy}
        confirmText={t("common.delete")}
        cancelText={t("common.cancel")}
        onConfirm={() => void remove()}
        onCancel={() => setDeleteTarget(null)}
      />
    </div>
  );
}
