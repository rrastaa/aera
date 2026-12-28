import { invoke } from "@tauri-apps/api/core";

export type FileCategory =
  | "document"
  | "spreadsheet"
  | "presentation"
  | "image"
  | "code"
  | "other";

export type FileSourceKind = "uploaded" | "generated";

export interface FileRecord {
  id: string;
  original_name: string;
  display_name: string;
  extension: string;
  mime_type: string;
  category: FileCategory;
  source_kind: FileSourceKind;
  storage_rel_path: string;
  size_bytes: number;
  sha256: string;
  status: "uploading" | "processing" | "ready" | "failed";
  page_count?: number | null;
  sheet_count?: number | null;
  slide_count?: number | null;
  image_width?: number | null;
  image_height?: number | null;
  summary_text?: string | null;
  metadata_json?: string | null;
  created_at: string;
  updated_at: string;
}

export interface ConversationFileEntry {
  file: FileRecord;
  link_role: "attachment" | "generated" | "reference";
  message_id?: string | null;
  linked_at: string;
}

export interface UploadFileResponse {
  file: FileRecord;
  deduplicated: boolean;
}

export interface FilePreviewResponse {
  file: FileRecord;
  preview_kind: "image" | "text" | "spreadsheet" | "metadata" | "html";
  text_preview?: string | null;
  data_url?: string | null;
  provenance_note?: string | null;
  truncated: boolean;
  conversation_ids: string[];
}

export interface FileFilter {
  source_kind?: FileSourceKind | "all";
  category?: FileCategory | "all";
  conversation_id?: string;
  search?: string;
}

export const ACCEPTED_FILE_EXTENSIONS =
  ".pdf,.docx,.txt,.md,.markdown,.rtf,.xlsx,.csv,.pptx,.png,.jpg,.jpeg,.webp,.rs,.ts,.tsx,.js,.jsx,.py,.go,.java,.kt,.swift,.c,.cpp,.h,.cs,.rb,.php,.sql,.json,.yaml,.yml,.toml,.xml,.html,.css,.scss,.sh,.log";

export function formatFileSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "0 B";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function arrayBufferToBase64(buffer: ArrayBuffer): string {
  const bytes = new Uint8Array(buffer);
  const chunkSize = 0x8000;
  let binary = "";
  for (let i = 0; i < bytes.length; i += chunkSize) {
    const slice = bytes.subarray(i, Math.min(i + chunkSize, bytes.length));
    binary += String.fromCharCode(...slice);
  }
  return window.btoa(binary);
}

export async function uploadBrowserFile(
  file: File,
  conversationId?: string | null,
  messageId?: string | null,
): Promise<UploadFileResponse> {
  const buffer = await file.arrayBuffer();
  const content_base64 = arrayBufferToBase64(buffer);
  return await invoke<UploadFileResponse>("upload_file_attachment", {
    payload: {
      filename: file.name,
      mime_type: file.type || null,
      content_base64,
      conversation_id: conversationId ?? null,
      message_id: messageId ?? null,
    },
  });
}

export async function uploadFileFromPath(
  filePath: string,
  conversationId?: string | null,
  messageId?: string | null,
): Promise<UploadFileResponse> {
  return await invoke<UploadFileResponse>("upload_file_from_path", {
    filePath,
    conversationId: conversationId ?? null,
    messageId: messageId ?? null,
  });
}

export async function linkFilesToMessage(
  fileIds: string[],
  conversationId: string,
  messageId: string,
  linkRole: "attachment" | "generated" | "reference" = "attachment",
): Promise<number> {
  if (fileIds.length === 0) return 0;
  return await invoke<number>("link_files_to_message", {
    fileIds,
    conversationId,
    messageId,
    linkRole,
  });
}

export async function listFiles(filter?: FileFilter): Promise<FileRecord[]> {
  return await invoke<FileRecord[]>("list_files", {
    filter: filter ?? null,
  });
}

export async function listConversationFiles(
  conversationId: string,
): Promise<ConversationFileEntry[]> {
  return await invoke<ConversationFileEntry[]>("list_conversation_files", {
    conversationId,
  });
}

export async function getFilePreview(fileId: string): Promise<FilePreviewResponse> {
  return await invoke<FilePreviewResponse>("get_file_preview", { fileId });
}

export async function renameStoredFile(
  fileId: string,
  newName: string,
): Promise<FileRecord> {
  return await invoke<FileRecord>("rename_stored_file", {
    fileId,
    newName,
  });
}

export async function deleteStoredFile(fileId: string): Promise<boolean> {
  return await invoke<boolean>("delete_stored_file", { fileId });
}

export async function exportStoredFile(
  fileId: string,
  destinationDir?: string | null,
  customFilename?: string | null,
): Promise<string> {
  return await invoke<string>("export_stored_file", {
    fileId,
    destinationDir: destinationDir ?? null,
    customFilename: customFilename ?? null,
  });
}

export interface ImageGenerationSpec {
  prompt: string;
  aspect_ratio?: "1:1" | "16:9" | "9:16" | "4:3" | "3:4";
  style?: string;
  filename?: string;
  provider?: "openai" | "gemini" | "tokenmurah";
  model?: string;
}

export interface ImageGenerationOutcome {
  file: FileRecord;
  job_id: string;
  provider_used: string;
  model_used: string;
  revised_prompt?: string | null;
}

export async function generateImageFile(
  spec: ImageGenerationSpec,
  conversationId?: string | null,
  messageId?: string | null,
): Promise<ImageGenerationOutcome> {
  return await invoke<ImageGenerationOutcome>("generate_image_file", {
    spec,
    conversationId: conversationId ?? null,
    messageId: messageId ?? null,
  });
}

export async function openStoredFile(fileId: string): Promise<string> {
  return await invoke<string>("open_stored_file", { fileId });
}

// ============================================================
// REPORT TEMPLATES SERVICE
// ============================================================

export type ReportOutputFormat = "docx" | "pdf" | "both" | "same";

export interface ReportTemplateProfile {
  file_id: string;
  filename: string;
  format: "docx" | "pdf";
  page_size: string;
  margins_cm: { top?: number; bottom?: number; left?: number; right?: number };
  primary_font: string;
  line_spacing: string;
  page_count: number;
  table_count: number;
  image_count: number;
  headers: string[];
  footers: string[];
  placeholders: string[];
  headings: { index?: number; page?: number; style?: string; text: string; font?: string | null; size_pt?: number | null }[];
  sample_paragraphs: { index?: number; page?: number; style?: string; text: string }[];
  summary: string;
}

export interface ReportTemplateRecord {
  id: string;
  file_id: string;
  name: string;
  description: string | null;
  template_format: "docx" | "pdf";
  default_output_format: ReportOutputFormat;
  profile_json: string | null;
  created_at: string;
  updated_at: string;
}

export const SELECT_REPORT_TEMPLATE_EVENT = "aera:select-report-template";
export const REPORT_TEMPLATES_UPDATED_EVENT = "aera:report-templates-updated";

export async function listReportTemplates(): Promise<ReportTemplateRecord[]> {
  return await invoke<ReportTemplateRecord[]>("list_report_templates");
}

export async function saveReportTemplate(
  fileId: string,
  name: string,
  description?: string | null,
  defaultOutputFormat: ReportOutputFormat = "same",
): Promise<ReportTemplateRecord> {
  const rec = await invoke<ReportTemplateRecord>("save_report_template", {
    fileId,
    name,
    description: description ?? null,
    defaultOutputFormat,
  });
  window.dispatchEvent(new Event(REPORT_TEMPLATES_UPDATED_EVENT));
  return rec;
}

export async function deleteReportTemplate(templateId: string): Promise<void> {
  await invoke<void>("delete_report_template", { templateId });
  window.dispatchEvent(new Event(REPORT_TEMPLATES_UPDATED_EVENT));
}

export async function inspectReportTemplate(fileId: string): Promise<ReportTemplateProfile> {
  return await invoke<ReportTemplateProfile>("inspect_report_template_command", { fileId });
}

export function parseTemplateProfile(jsonStr: string | null): ReportTemplateProfile | null {
  if (!jsonStr) return null;
  try {
    return JSON.parse(jsonStr) as ReportTemplateProfile;
  } catch {
    return null;
  }
}
