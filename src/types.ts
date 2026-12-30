export interface ProviderConfig {
  asrModel: string;
  llmModel: string;
  base: string;
  asrBase: string;
  llmBase: string;
  asrWire: string;
  thinking: string;
  volcAppId: string;
}

export interface Hotword {
  canonical: string;
  aliases: string[];
  pattern: string;
}

export interface CorrectionSuggestion {
  heard: string;
  corrected: string;
  seen: number;
  state: string;
}

export interface DictationSettings {
  asrProvider: string;
  llmProvider: string;
  talkMode: string;
  polishLevel: string;
  preference: string;
  dictateHotkey: string;
  translateHotkey: string;
  commandHotkey: string;
  pasteLastHotkey: string;
  returnToField: boolean;
  autoAddCorrections: boolean;
  autoAdded: string[];
  autoRemoved: string[];
  correctionSuggestions: CorrectionSuggestion[];
  thinking: string;
  microphone: string;
  localMirror: string;
  localDownloadSkipped: boolean;
  localAsrId: string;
  localLlmId: string;
  localIdleMinutes: number;
  targetLanguage: string;
  historyRetention: string;
  windowTranslucent: boolean;
  indicatorPlace: string;
  groqRateLimitFallback: boolean;
  sounds: boolean;
  hideIndicatorFullscreen: boolean;
  uiLanguage: string;
  providers: Record<string, ProviderConfig>;
  hotwords: Hotword[];
}

export interface BundleInfo {
  id: string;
  label: string;
  asrProvider: string;
  llmProvider: string;
  asrModel: string;
  llmModel: string;
  monthlyUsd: string;
  note: string;
}

export interface PresetInfo {
  id: string;
  label: string;
  asrReady: boolean;
  llmReady: boolean;
  baseEditable: boolean;
  defaultBase: string;
  defaultAsr: string;
  defaultLlm: string;
  asrModels: string[];
  llmModels: string[];
  asrWire: string;
  note: string;
  verified: string;
}

export interface PermissionInfo {
  microphone: string;
  accessibility: string;
  platform: string;
  guidance: string;
  microphoneState: string;
  accessibilityState: string;
  inputMonitoringState: string;
  prompt: string;
  promptAction: string;
}

export interface LocalModel {
  id: string;
  name: string;
  role: string;
  license: string;
  languages: string;
  runtime: string;
  memory: string;
  notes: string;
  sizeBytes: number;
  state: string;
  receivedBytes: number;
  message: string;
  recommended: boolean;
  active: boolean;
  available: boolean;
}

export interface LocalLibrary {
  mirror: string;
  diskBytes: number;
  asrReady: boolean;
  llmReady: boolean;
  fallbackReady: boolean;
  reminder: string;
  skipped: boolean;
  hardwareSummary: string;
  recommendedAsr: string;
  recommendedLlm: string;
  activeAsr: string;
  activeLlm: string;
  downloading: string;
  attribution: string;
  skipWarning: string;
  models: LocalModel[];
}

export interface LocalProgress {
  id: string;
  phase: string;
  received: number;
  total: number;
  message: string;
}

export interface CompareRow {
  provider: string;
  label: string;
  asrModel: string;
  llmModel: string;
  raw: string;
  polished: string;
  asrMs: number;
  totalMs: number;
  error: string;
  hotwordsKept: number;
  hotwordsOffered: number;
  hotwordLimit: number;
}

export interface CompareReport {
  createdAt: string;
  rows: CompareRow[];
}

export interface Snapshot {
  settings: DictationSettings;
  hotkeyLabels: string[];
  hotkeyChords: string[];
  warnings: string[];
  verifiedOn: string;
  keys: Record<string, boolean>;
  presets: PresetInfo[];
  bundles: BundleInfo[];
  permissions: PermissionInfo;
  listener: string;
  secureStore: string;
  logPath: string;
  routeLabel: string;
  routeDetail: string;
  routeNotice: string;
  connectivity: string;
  phase: string;
  latestHistoryId: string | null;
  version: string;
  devKeyStore: boolean;
  local: LocalLibrary;
  language: string;
}

export interface HistoryEntry {
  id: string;
  createdAtMs: number;
  appVersion: string;
  mode: string;
  route: string;
  provider: string;
  polishLevel: string;
  raw: string;
  ruled: string;
  text: string;
  usedFallback: boolean;
  note: string;
  audioKept: boolean;
  dictionaryApplied?: string[];
  dictionaryPossible?: string[];
}

export interface PhaseEvent {
  phase: string;
  route: string;
  message: string;
  elapsedMs: number;
  level: number;
  text: string;
  mode?: string;
}

export interface CaptureEvent {
  mode: string;
  hotkey: string;
  label: string;
  phase: "pending" | "idle" | string;
}

export interface UpdateState {
  version: string;
  commit: string;
  fullVersion: string;
  channel: string;
  endpoint: string;
  phase: string;
  message: string;
  availableVersion: string | null;
  receivedBytes: number | null;
  totalBytes: number | null;
}

export function escapeHtml(value: string): string {
  return value
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

export function isPreview(): boolean {
  return new URLSearchParams(location.search).get("preview") === "1";
}
