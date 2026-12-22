import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useSearchParams } from "react-router-dom";
import { Cpu, Download, Mic, Plus, Search, Sparkles, Trash2, Zap } from "lucide-react";
import { modelsApi, type ProviderDraft, type ProviderPreset } from "@/api/models";
import {
  mediaApi,
  onnxApi,
  searchApi,
  voiceApi,
  type MediaPreset,
  type MediaSettings,
  type OnnxCatalogItem,
  type SearchStatus,
  type VoiceProvider,
} from "@/api/settingsExtra";
import type { Provider, ResolvedModel } from "@/api/types";
import { PageHeader } from "@/components/PageHeader";
import { SectionCard } from "@/components/SectionCard";
import {
  Button,
  ConfirmDialog,
  Empty,
  Field,
  IconButton,
  Input,
  Modal,
  Select,
  Skeleton,
  Switch,
  Tabs,
  Tag,
  toast,
} from "@/ui";

type TabKey = "providers" | "voice" | "search" | "media" | "embedding";
const TABS: TabKey[] = ["providers", "voice", "search", "media", "embedding"];

export default function ModelsPage() {
  const { t } = useTranslation();
  const [searchParams, setSearchParams] = useSearchParams();
  const rawTab = searchParams.get("tab");
  const tab: TabKey = TABS.includes(rawTab as TabKey) ? (rawTab as TabKey) : "providers";

  const selectTab = (next: string) => {
    const params = new URLSearchParams(searchParams);
    params.set("tab", next);
    setSearchParams(params, { replace: true });
  };

  return (
    <div className="hc-page">
      <PageHeader title={t("models.title")} description={t("models.subtitle")} />
      <Tabs
        ariaLabel={t("models.title")}
        value={tab}
        onChange={selectTab}
        items={[
          { key: "providers", label: t("models.providers"), icon: <Cpu size={14} /> },
          { key: "voice", label: t("models.voice"), icon: <Mic size={14} /> },
          { key: "search", label: t("models.search"), icon: <Search size={14} /> },
          { key: "media", label: t("models.media"), icon: <Sparkles size={14} /> },
          { key: "embedding", label: t("models.embedding"), icon: <Download size={14} /> },
        ]}
      />
      <div style={{ marginTop: "var(--hc-sp-md)" }}>
        {tab === "providers" ? (
          <ProvidersTab />
        ) : tab === "voice" ? (
          <VoiceTab />
        ) : tab === "search" ? (
          <SearchTab />
        ) : tab === "media" ? (
          <MediaTab />
        ) : (
          <EmbeddingTab />
        )}
      </div>
    </div>
  );
}

/* ---- providers --------------------------------------------------------- */
function ProvidersTab() {
  const { t } = useTranslation();
  const [providers, setProviders] = useState<Provider[]>([]);
  const [presets, setPresets] = useState<ProviderPreset[]>([]);
  const [resolved, setResolved] = useState<ResolvedModel[]>([]);
  const [active, setActive] = useState<{ provider_name: string; model: string } | null>(null);
  const [loading, setLoading] = useState(true);
  const [createOpen, setCreateOpen] = useState(false);
  const [draft, setDraft] = useState<ProviderDraft>({
    name: "",
    kind: "openai",
    base_url: "",
    api_key: "",
  });
  const [busy, setBusy] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<Provider | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [list, models, current] = await Promise.all([
        modelsApi.adminList().catch(() => modelsApi.list()),
        modelsApi.resolved().catch(() => []),
        modelsApi.activeModel().catch(() => null),
      ]);
      setProviders(list);
      setResolved(models);
      setActive(current);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.loadFailed"));
    } finally {
      setLoading(false);
    }
  }, [t]);

  useEffect(() => {
    void load();
    modelsApi
      .presets()
      .then(setPresets)
      .catch(() => setPresets([]));
  }, [load]);

  const create = async () => {
    if (!draft.name.trim()) return;
    setBusy(true);
    try {
      await modelsApi.create({
        ...draft,
        name: draft.name.trim(),
        models: draft.models?.filter(Boolean),
      });
      setCreateOpen(false);
      setDraft({ name: "", kind: "openai", base_url: "", api_key: "" });
      await load();
      toast.success(t("common.success"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  const test = async (provider: Provider) => {
    try {
      const result = await modelsApi.test(provider.provider_id);
      if (result.ok) toast.success(t("models.testOk"));
      else toast.error(result.message || t("models.testFail"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("models.testFail"));
    }
  };

  const remove = async () => {
    if (!deleteTarget) return;
    setBusy(true);
    try {
      await modelsApi.remove(deleteTarget.provider_id);
      setDeleteTarget(null);
      await load();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  const setDefault = async (ref: string) => {
    const model = resolved.find((row) => row.ref === ref);
    if (!model) return;
    try {
      const next = await modelsApi.setActiveModel({
        provider_name: model.provider_name,
        model: model.model,
      });
      setActive(next);
      toast.success(t("common.success"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    }
  };

  return (
    <>
      <div className="hc-row" style={{ justifyContent: "flex-end", marginBottom: 12 }}>
        <Button variant="primary" icon={<Plus size={15} />} onClick={() => setCreateOpen(true)}>
          {t("models.addProvider")}
        </Button>
      </div>

      <div className="hc-grid hc-grid--2" style={{ marginBottom: "var(--hc-sp-md)" }}>
        <SectionCard title={t("models.activeModel")}>
          {active ? (
            <div className="hc-row-between">
              <div>
                <div style={{ fontWeight: "var(--hc-fw-medium)" }}>{active.model}</div>
                <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-3)" }}>
                  {active.provider_name}
                </div>
              </div>
              <Tag tone="success">{t("common.active")}</Tag>
            </div>
          ) : (
            <div className="hc-muted" style={{ fontSize: "var(--hc-fs-xs)" }}>
              {t("models.noProviderDesc")}
            </div>
          )}
          {resolved.length > 0 ? (
            <div style={{ marginTop: 12 }}>
              <Field label={t("models.setActive")} htmlFor="active-model">
                <Select
                  id="active-model"
                  value={resolved.find((row) => row.model === active?.model)?.ref ?? ""}
                  onChange={(event) => void setDefault(event.target.value)}
                  placeholder={t("models.activeModel")}
                  options={resolved.map((row) => ({
                    value: row.ref,
                    label: `${row.provider_name} · ${row.model}`,
                  }))}
                />
              </Field>
            </div>
          ) : null}
        </SectionCard>

        <SectionCard title={t("models.providers")}>
          {loading ? (
            <Skeleton height={40} />
          ) : providers.length === 0 ? (
            <Empty icon={<Cpu size={18} />} title={t("models.noProvider")} />
          ) : (
            <div className="hc-stack">
              {providers.map((provider) => (
                <div className="hc-row-between" key={provider.provider_id}>
                  <div style={{ minWidth: 0 }}>
                    <div className="hc-truncate" style={{ fontWeight: "var(--hc-fw-medium)" }}>
                      {provider.name}
                    </div>
                    <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                      {provider.kind}
                      {provider.base_url ? ` · ${provider.base_url}` : ""}
                    </div>
                  </div>
                  <div className="hc-row">
                    <Button
                      size="sm"
                      variant="ghost"
                      icon={<Zap size={12} />}
                      onClick={() => void test(provider)}
                    >
                      {t("models.test")}
                    </Button>
                    <IconButton
                      label={t("common.delete")}
                      size="sm"
                      icon={<Trash2 size={13} />}
                      onClick={() => setDeleteTarget(provider)}
                    />
                  </div>
                </div>
              ))}
            </div>
          )}
        </SectionCard>
      </div>

      <Modal
        open={createOpen}
        onClose={() => setCreateOpen(false)}
        title={t("models.addProvider")}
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
          {presets.length > 0 ? (
            <Field label={t("models.preset")} htmlFor="provider-preset">
              <Select
                id="provider-preset"
                value=""
                placeholder={t("models.custom")}
                onChange={(event) => {
                  const preset = presets.find((row) => row.id === event.target.value);
                  if (!preset) return;
                  setDraft((prev) => ({
                    ...prev,
                    name: preset.name,
                    kind: preset.kind,
                    base_url: preset.base_url ?? "",
                    models: preset.models,
                  }));
                }}
                options={presets.map((preset) => ({ value: preset.id, label: preset.name }))}
              />
            </Field>
          ) : null}
          <Field label={t("common.name")} required htmlFor="provider-name">
            <Input
              id="provider-name"
              value={draft.name}
              onChange={(event) => setDraft((prev) => ({ ...prev, name: event.target.value }))}
            />
          </Field>
          <Field label={t("models.baseUrl")} htmlFor="provider-base">
            <Input
              id="provider-base"
              value={draft.base_url ?? ""}
              placeholder="https://api.openai.com/v1"
              onChange={(event) => setDraft((prev) => ({ ...prev, base_url: event.target.value }))}
            />
          </Field>
          <Field label={t("models.apiKey")} htmlFor="provider-key">
            <Input
              id="provider-key"
              type="password"
              value={draft.api_key ?? ""}
              onChange={(event) => setDraft((prev) => ({ ...prev, api_key: event.target.value }))}
            />
          </Field>
          <Field
            label={t("models.models")}
            hint={t("models.providerModelHint")}
            htmlFor="provider-models"
          >
            <Input
              id="provider-models"
              value={(draft.models ?? []).join(", ")}
              onChange={(event) =>
                setDraft((prev) => ({
                  ...prev,
                  models: event.target.value
                    .split(",")
                    .map((item) => item.trim())
                    .filter(Boolean),
                }))
              }
            />
          </Field>
        </div>
      </Modal>

      <ConfirmDialog
        open={Boolean(deleteTarget)}
        title={t("common.delete")}
        description={t("models.deleteConfirm")}
        danger
        busy={busy}
        confirmText={t("common.delete")}
        cancelText={t("common.cancel")}
        onConfirm={() => void remove()}
        onCancel={() => setDeleteTarget(null)}
      />
    </>
  );
}

/* ---- voice ------------------------------------------------------------- */
function VoiceTab() {
  const { t } = useTranslation();
  const [providers, setProviders] = useState<VoiceProvider[]>([]);
  const [active, setActive] = useState<{ stt?: string | null; tts?: string | null }>({});
  const [loading, setLoading] = useState(true);
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState({
    name: "",
    kind: "openai",
    capability: "stt",
    base_url: "",
    api_key: "",
  });
  const [busy, setBusy] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<VoiceProvider | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [list, current] = await Promise.all([
        voiceApi.list().catch(() => []),
        voiceApi.active().catch(() => ({})),
      ]);
      setProviders(list);
      setActive(current);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const create = async () => {
    if (!draft.name.trim()) return;
    setBusy(true);
    try {
      await voiceApi.create({
        name: draft.name.trim(),
        kind: draft.kind,
        capability: draft.capability,
        base_url: draft.base_url || undefined,
        api_key: draft.api_key || undefined,
      });
      setOpen(false);
      setDraft({ name: "", kind: "openai", capability: "stt", base_url: "", api_key: "" });
      await load();
      toast.success(t("common.success"));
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
      await voiceApi.remove(deleteTarget.id);
      setDeleteTarget(null);
      await load();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <div className="hc-row" style={{ justifyContent: "flex-end", marginBottom: 12 }}>
        <Button variant="primary" icon={<Plus size={15} />} onClick={() => setOpen(true)}>
          {t("models.addVoice")}
        </Button>
      </div>

      <div className="hc-grid hc-grid--2">
        <SectionCard title={t("models.voiceActive")}>
          <div className="hc-stack">
            <Field label="STT" htmlFor="voice-stt">
              <Select
                id="voice-stt"
                value={active.stt ?? ""}
                onChange={(event) => {
                  const next = { ...active, stt: event.target.value || null };
                  setActive(next);
                  void voiceApi.setActive(next).catch((error: unknown) =>
                    toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                  );
                }}
                options={[
                  { value: "", label: t("common.disabled") },
                  ...providers
                    .filter((row) => row.capability === "stt")
                    .map((row) => ({ value: row.name, label: row.name })),
                ]}
              />
            </Field>
            <Field label="TTS" htmlFor="voice-tts">
              <Select
                id="voice-tts"
                value={active.tts ?? ""}
                onChange={(event) => {
                  const next = { ...active, tts: event.target.value || null };
                  setActive(next);
                  void voiceApi.setActive(next).catch((error: unknown) =>
                    toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                  );
                }}
                options={[
                  { value: "", label: t("common.disabled") },
                  ...providers
                    .filter((row) => row.capability === "tts")
                    .map((row) => ({ value: row.name, label: row.name })),
                ]}
              />
            </Field>
          </div>
        </SectionCard>

        <SectionCard title={t("models.voiceProviders")}>
          {loading ? (
            <Skeleton height={60} />
          ) : providers.length === 0 ? (
            <Empty icon={<Mic size={18} />} title={t("common.empty")} />
          ) : (
            <div className="hc-stack">
              {providers.map((provider) => (
                <div className="hc-row-between" key={provider.id}>
                  <div style={{ minWidth: 0 }}>
                    <div>{provider.name}</div>
                    <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                      {provider.kind} · {provider.capability}
                    </div>
                  </div>
                  <div className="hc-row">
                    <Button
                      size="sm"
                      variant="ghost"
                      icon={<Zap size={12} />}
                      onClick={() => {
                        void voiceApi
                          .test(provider.id)
                          .then((result) =>
                            result.ok
                              ? toast.success(t("models.testOk"))
                              : toast.error(result.error || t("models.testFail")),
                          )
                          .catch((error: unknown) =>
                            toast.error(
                              error instanceof Error ? error.message : t("models.testFail"),
                            ),
                          );
                      }}
                    >
                      {t("models.test")}
                    </Button>
                    <IconButton
                      label={t("common.delete")}
                      size="sm"
                      icon={<Trash2 size={13} />}
                      onClick={() => setDeleteTarget(provider)}
                    />
                  </div>
                </div>
              ))}
            </div>
          )}
        </SectionCard>
      </div>

      <Modal
        open={open}
        onClose={() => setOpen(false)}
        title={t("models.addVoice")}
        footer={
          <>
            <Button variant="ghost" onClick={() => setOpen(false)}>
              {t("common.cancel")}
            </Button>
            <Button variant="primary" loading={busy} onClick={() => void create()}>
              {t("common.create")}
            </Button>
          </>
        }
      >
        <div className="hc-stack">
          <Field label={t("common.name")} required htmlFor="voice-name">
            <Input
              id="voice-name"
              value={draft.name}
              onChange={(event) => setDraft((prev) => ({ ...prev, name: event.target.value }))}
            />
          </Field>
          <Field label={t("models.voiceKind")} htmlFor="voice-kind">
            <Input
              id="voice-kind"
              value={draft.kind}
              onChange={(event) => setDraft((prev) => ({ ...prev, kind: event.target.value }))}
            />
          </Field>
          <Field label={t("models.voiceCapability")} htmlFor="voice-cap">
            <Select
              id="voice-cap"
              value={draft.capability}
              onChange={(event) =>
                setDraft((prev) => ({ ...prev, capability: event.target.value }))
              }
              options={[
                { value: "stt", label: "STT" },
                { value: "tts", label: "TTS" },
              ]}
            />
          </Field>
          <Field label={t("models.baseUrl")} htmlFor="voice-base">
            <Input
              id="voice-base"
              value={draft.base_url}
              onChange={(event) => setDraft((prev) => ({ ...prev, base_url: event.target.value }))}
            />
          </Field>
          <Field label={t("models.apiKey")} htmlFor="voice-key">
            <Input
              id="voice-key"
              type="password"
              value={draft.api_key}
              onChange={(event) => setDraft((prev) => ({ ...prev, api_key: event.target.value }))}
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
    </>
  );
}

/* ---- search ------------------------------------------------------------ */
function SearchTab() {
  const { t } = useTranslation();
  const [status, setStatus] = useState<SearchStatus | null>(null);
  const [source, setSource] = useState("");
  const [loading, setLoading] = useState(true);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [next, current] = await Promise.all([
        searchApi.status().catch(() => null),
        searchApi.source().catch(() => null),
      ]);
      setStatus(next);
      setSource(current?.effective ?? "");
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  return (
    <SectionCard title={t("models.search")} description={t("models.searchDesc")}>
      {loading ? (
        <Skeleton height={120} />
      ) : (
        <div className="hc-stack">
          <div className="hc-row-between">
            <span className="hc-muted">{t("models.searchSource")}</span>
            <Tag tone="info">{source || "—"}</Tag>
          </div>
          <Field label={t("models.searchSource")} htmlFor="search-source">
            <div className="hc-row">
              <Input
                id="search-source"
                value={source}
                onChange={(event) => setSource(event.target.value)}
                placeholder="happy / duckduckgo / tavily"
              />
              <Button
                variant="primary"
                onClick={() => {
                  void searchApi
                    .putSource(source)
                    .then(() => {
                      toast.success(t("common.saved"));
                      return load();
                    })
                    .catch((error: unknown) =>
                      toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                    );
                }}
              >
                {t("common.save")}
              </Button>
            </div>
          </Field>
          {status?.providers?.length ? (
            <div className="hc-list">
              {status.providers.map((provider) => (
                <div className="hc-list-row" key={provider.id}>
                  <div className="hc-grow">{provider.name || provider.id}</div>
                  <Tag tone={provider.configured ? "success" : "neutral"}>
                    {provider.configured ? t("common.enabled") : t("common.disabled")}
                  </Tag>
                  <Button
                    size="sm"
                    variant="ghost"
                    icon={<Zap size={12} />}
                    onClick={() => {
                      void searchApi
                        .test(provider.id)
                        .then((result) =>
                          result.ok
                            ? toast.success(t("models.testOk"))
                            : toast.error(result.message || t("models.testFail")),
                        )
                        .catch((error: unknown) =>
                          toast.error(error instanceof Error ? error.message : t("models.testFail")),
                        );
                    }}
                  >
                    {t("models.test")}
                  </Button>
                </div>
              ))}
            </div>
          ) : null}
        </div>
      )}
    </SectionCard>
  );
}

/* ---- media ------------------------------------------------------------- */
function MediaTab() {
  const { t } = useTranslation();
  const [settings, setSettings] = useState<MediaSettings | null>(null);
  const [presets, setPresets] = useState<MediaPreset[]>([]);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [next, list] = await Promise.all([
        mediaApi.get().catch(() => null),
        mediaApi.presets().catch(() => []),
      ]);
      setSettings(next);
      setPresets(list);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const save = async (next: MediaSettings) => {
    setSettings(next);
    setBusy(true);
    try {
      await mediaApi.put(next);
      toast.success(t("common.saved"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  return (
    <SectionCard title={t("models.media")} description={t("models.mediaDesc")}>
      {loading || !settings ? (
        <Skeleton height={160} />
      ) : (
        <div className="hc-stack">
          <div className="hc-row-between">
            <span>{t("common.enabled")}</span>
            <Switch
              label={t("common.enabled")}
              checked={settings.enabled}
              disabled={busy}
              onChange={(checked) => void save({ ...settings, enabled: checked })}
            />
          </div>

          <Field label={t("models.defaultImage")} htmlFor="media-image">
            <Select
              id="media-image"
              value={settings.default_image_provider ?? ""}
              onChange={(event) =>
                void save({ ...settings, default_image_provider: event.target.value || null })
              }
              options={[
                { value: "", label: "—" },
                ...settings.providers.map((row) => ({ value: row.id, label: row.display_name })),
              ]}
            />
          </Field>
          <Field label={t("models.defaultVideo")} htmlFor="media-video">
            <Select
              id="media-video"
              value={settings.default_video_provider ?? ""}
              onChange={(event) =>
                void save({ ...settings, default_video_provider: event.target.value || null })
              }
              options={[
                { value: "", label: "—" },
                ...settings.providers.map((row) => ({ value: row.id, label: row.display_name })),
              ]}
            />
          </Field>

          <div className="hc-section-title">{t("models.mediaProviders")}</div>
          {settings.providers.length === 0 ? (
            <Empty icon={<Sparkles size={18} />} title={t("common.empty")} />
          ) : (
            <div className="hc-list">
              {settings.providers.map((provider) => (
                <div className="hc-list-row" key={provider.id}>
                  <div className="hc-grow" style={{ minWidth: 0 }}>
                    <div>{provider.display_name}</div>
                    <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                      {provider.provider} · {provider.image_model} / {provider.video_model}
                    </div>
                  </div>
                  <Tag tone={provider.api_key_set ? "success" : "warning"}>
                    {provider.api_key_set ? t("models.keySet") : t("models.keyMissing")}
                  </Tag>
                  <Button
                    size="sm"
                    variant="ghost"
                    icon={<Zap size={12} />}
                    onClick={() => {
                      void mediaApi
                        .test({ kind: "credentials", provider })
                        .then((result) =>
                          result.ok
                            ? toast.success(t("models.testOk"))
                            : toast.error(result.error || t("models.testFail")),
                        )
                        .catch((error: unknown) =>
                          toast.error(error instanceof Error ? error.message : t("models.testFail")),
                        );
                    }}
                  >
                    {t("models.test")}
                  </Button>
                </div>
              ))}
            </div>
          )}

          {presets.length > 0 ? (
            <div>
              <div className="hc-section-title">{t("models.addFromPreset")}</div>
              <div className="hc-row" style={{ flexWrap: "wrap" }}>
                {presets.map((preset) => (
                  <Button
                    key={preset.provider}
                    size="sm"
                    variant="soft"
                    icon={<Plus size={12} />}
                    onClick={() => {
                      const id = `${preset.provider}-${settings.providers.length + 1}`;
                      void save({
                        ...settings,
                        providers: [
                          ...settings.providers,
                          {
                            id,
                            provider: preset.provider,
                            display_name: preset.display_name,
                            enabled: true,
                            base_url: preset.base_url,
                            image_enabled: true,
                            video_enabled: true,
                            image_model: preset.image_models[0] ?? "",
                            video_model: preset.video_models[0] ?? "",
                          },
                        ],
                      });
                    }}
                  >
                    {preset.display_name}
                  </Button>
                ))}
              </div>
            </div>
          ) : null}
        </div>
      )}
    </SectionCard>
  );
}

/* ---- embedding --------------------------------------------------------- */
function EmbeddingTab() {
  const { t } = useTranslation();
  const [providers, setProviders] = useState<Provider[]>([]);
  const [catalog, setCatalog] = useState<OnnxCatalogItem[]>([]);
  const [loading, setLoading] = useState(true);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [list, items] = await Promise.all([
        modelsApi.adminList().catch(() => []),
        onnxApi.catalog().catch(() => []),
      ]);
      setProviders(list.filter((row) => (row as { purpose?: string }).purpose === "embedding"));
      setCatalog(items);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  return (
    <div className="hc-stack">
      <SectionCard title={t("models.embeddingProviders")}>
        {loading ? (
          <Skeleton height={80} />
        ) : providers.length === 0 ? (
          <Empty title={t("common.empty")} />
        ) : (
          <div className="hc-list">
            {providers.map((provider) => (
              <div className="hc-list-row" key={provider.provider_id}>
                <div className="hc-grow">
                  <div>{provider.name}</div>
                  <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                    {provider.kind}
                  </div>
                </div>
                <Tag tone="info">embedding</Tag>
              </div>
            ))}
          </div>
        )}
      </SectionCard>

      <SectionCard title={t("models.localOnnx")} description={t("models.localOnnxDesc")}>
        {loading ? (
          <Skeleton height={80} />
        ) : catalog.length === 0 ? (
          <Empty title={t("common.empty")} />
        ) : (
          <div className="hc-list">
            {catalog.map((item) => (
              <div className="hc-list-row" key={item.name}>
                <div className="hc-grow" style={{ minWidth: 0 }}>
                  <div>{item.display_name || item.name}</div>
                  <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                    {item.name}
                  </div>
                </div>
                <Tag tone={item.downloaded ? "success" : "neutral"}>
                  {item.downloaded ? t("common.installed") : t("common.optional")}
                </Tag>
                {!item.downloaded ? (
                  <Button
                    size="sm"
                    variant="soft"
                    icon={<Download size={12} />}
                    onClick={() => {
                      void onnxApi
                        .download({ model: item.name })
                        .then(() => load())
                        .catch((error: unknown) =>
                          toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                        );
                    }}
                  >
                    {t("common.download")}
                  </Button>
                ) : null}
              </div>
            ))}
          </div>
        )}
      </SectionCard>
    </div>
  );
}
