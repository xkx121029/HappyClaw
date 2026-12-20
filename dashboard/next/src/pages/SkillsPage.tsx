import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Package, Plus, Search, Trash2 } from "lucide-react";
import { skillsApi } from "@/api/resources";
import type { SkillPackage } from "@/api/types";
import { PageHeader } from "@/components/PageHeader";
import {
  Button,
  ConfirmDialog,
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

export default function SkillsPage() {
  const { t } = useTranslation();
  const [packages, setPackages] = useState<SkillPackage[]>([]);
  const [loading, setLoading] = useState(true);
  const [createOpen, setCreateOpen] = useState(false);
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [busy, setBusy] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<SkillPackage | null>(null);
  const [hubQuery, setHubQuery] = useState("");
  const [hubResults, setHubResults] = useState<Array<Record<string, unknown>>>([]);
  const [hubOpen, setHubOpen] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setPackages(await skillsApi.list());
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.loadFailed"));
      setPackages([]);
    } finally {
      setLoading(false);
    }
  }, [t]);

  useEffect(() => {
    void load();
  }, [load]);

  const create = async () => {
    if (!name.trim()) return;
    setBusy(true);
    try {
      await skillsApi.create({ name: name.trim(), description: description.trim() || undefined });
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
      await skillsApi.remove(deleteTarget.package_id);
      setDeleteTarget(null);
      await load();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  const searchHub = async () => {
    if (!hubQuery.trim()) return;
    try {
      const result = await skillsApi.hubSearch(hubQuery.trim());
      setHubResults(Array.isArray(result) ? result : []);
      setHubOpen(true);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.loadFailed"));
    }
  };

  return (
    <div className="hc-page">
      <PageHeader
        title={t("resources.skills")}
        description={t("resources.subtitle")}
        actions={
          <>
            <div className="hc-row">
              <Input
                size="sm"
                value={hubQuery}
                placeholder={t("common.search")}
                aria-label={t("common.search")}
                icon={<Search size={13} />}
                onChange={(event) => setHubQuery(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") void searchHub();
                }}
              />
              <Button size="sm" variant="secondary" onClick={() => void searchHub()}>
                {t("resources.install")}
              </Button>
            </div>
            <Button variant="primary" icon={<Plus size={15} />} onClick={() => setCreateOpen(true)}>
              {t("common.create")}
            </Button>
          </>
        }
      />

      {loading ? (
        <div className="hc-grid hc-grid--auto">
          <Skeleton height={120} />
          <Skeleton height={120} />
        </div>
      ) : packages.length === 0 ? (
        <Empty
          icon={<Package size={20} />}
          title={t("resources.skillsEmpty")}
          description={t("resources.skillsEmptyDesc")}
          action={
            <Button variant="primary" onClick={() => setCreateOpen(true)}>
              {t("common.create")}
            </Button>
          }
        />
      ) : (
        <div className="hc-grid hc-grid--auto">
          {packages.map((pack) => (
            <article className="hc-card hc-card--pad hc-card--hover" key={pack.package_id}>
              <div className="hc-row-between">
                <div className="hc-row">
                  <span className="hc-empty__icon" style={{ width: 32, height: 32 }}>
                    <Package size={16} />
                  </span>
                  <div>
                    <div style={{ fontWeight: "var(--hc-fw-medium)" }}>{pack.name}</div>
                    <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                      {pack.version ? `v${pack.version}` : pack.package_id}
                    </div>
                  </div>
                </div>
                <IconButton
                  label={t("common.delete")}
                  size="sm"
                  icon={<Trash2 size={13} />}
                  onClick={() => setDeleteTarget(pack)}
                />
              </div>
              <p style={{ fontSize: "var(--hc-fs-xs)", color: "var(--hc-text-3)", marginTop: 8 }}>
                {pack.description || "—"}
              </p>
              <div className="hc-row" style={{ marginTop: 8 }}>
                {pack.skill_count != null ? (
                  <Tag outline>
                    {pack.skill_count} {t("personalization.skills")}
                  </Tag>
                ) : null}
                {pack.writable ? <Tag tone="brand">{t("common.edit")}</Tag> : null}
              </div>
            </article>
          ))}
        </div>
      )}

      <Modal
        open={createOpen}
        onClose={() => setCreateOpen(false)}
        title={t("common.create")}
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
          <Field label={t("common.name")} required htmlFor="pack-name">
            <Input id="pack-name" value={name} onChange={(event) => setName(event.target.value)} autoFocus />
          </Field>
          <Field label={t("common.description")} htmlFor="pack-desc">
            <Textarea
              id="pack-desc"
              rows={3}
              value={description}
              onChange={(event) => setDescription(event.target.value)}
            />
          </Field>
        </div>
      </Modal>

      <Modal open={hubOpen} onClose={() => setHubOpen(false)} title={t("resources.install")} size="lg">
        {hubResults.length === 0 ? (
          <Empty title={t("common.noResult")} />
        ) : (
          <div className="hc-list">
            {hubResults.map((row, index) => {
              const slug = String(row.slug ?? row.id ?? index);
              const title = String(row.name ?? row.title ?? slug);
              return (
                <div className="hc-list-row" key={slug}>
                  <div className="hc-grow">
                    <div>{title}</div>
                    <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                      {String(row.description ?? "")}
                    </div>
                  </div>
                  <Button
                    size="sm"
                    variant="soft"
                    onClick={() => {
                      void skillsApi
                        .installFromHub({ slug, name: title })
                        .then(() => {
                          setHubOpen(false);
                          void load();
                          toast.success(t("common.success"));
                        })
                        .catch((error: unknown) =>
                          toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                        );
                    }}
                  >
                    {t("resources.install")}
                  </Button>
                </div>
              );
            })}
          </div>
        )}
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
