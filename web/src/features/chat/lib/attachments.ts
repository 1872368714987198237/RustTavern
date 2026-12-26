/**
 * Composer attachments: turn dropped, pasted or picked `File` objects into
 * `ChatAttachment` DTOs. Limits mirror the Rust validator:
 * at most 8 per message, 10MB image data URL, 256KB text.
 */
import type { AttachmentKind, ChatAttachment } from '@/generated';

export const MAX_ATTACHMENTS = 8;
export const MAX_IMAGE_BYTES = 10 * 1024 * 1024;
export const MAX_TEXT_BYTES = 256 * 1024;
export const TEXT_EXTENSIONS = [
  '.txt', '.md', '.ts', '.tsx', '.js', '.jsx', '.rs', '.py', '.json',
  '.yaml', '.yml', '.csv', '.log', '.html', '.css', '.sql',
] as const;

const IMAGE_MIME: Record<string, string> = {
  '.png': 'image/png', '.jpg': 'image/jpeg', '.jpeg': 'image/jpeg', '.gif': 'image/gif',
  '.webp': 'image/webp', '.bmp': 'image/bmp', '.svg': 'image/svg+xml',
};

let idCounter = 0;

function newAttachmentId(kind: AttachmentKind): string {
  idCounter += 1;
  const random =
    typeof globalThis.crypto?.randomUUID === 'function'
      ? globalThis.crypto.randomUUID()
      : `${Date.now().toString(36)}-${idCounter}`;
  return `${kind}-${random}`;
}

function extensionOf(name: string): string {
  const normalized = name.trim().toLowerCase();
  const dot = normalized.lastIndexOf('.');
  return dot > 0 ? normalized.slice(dot) : '';
}

function imageMimeFor(file: File): string | null {
  if (file.type.startsWith('image/')) return file.type;
  return IMAGE_MIME[extensionOf(file.name)] ?? null;
}

export function isImageFile(file: File): boolean {
  return imageMimeFor(file) !== null;
}

export function isSupportedTextFile(file: File): boolean {
  return (TEXT_EXTENSIONS as readonly string[]).includes(extensionOf(file.name));
}

async function readFile(file: File, mode: 'data-url' | 'text'): Promise<string> {
  const { promise, resolve, reject } = Promise.withResolvers<string>();
  const reader = new FileReader();
  reader.onload = () => resolve(typeof reader.result === 'string' ? reader.result : '');
  reader.onerror = () => reject(new Error(`读取文件失败：${file.name}`));
  if (mode === 'data-url') reader.readAsDataURL(file);
  else reader.readAsText(file);
  return promise;
}

/** Converts one file; throws a user-facing message when unsupported or too large. */
export async function fileToAttachment(file: File): Promise<ChatAttachment> {
  const name = file.name.trim() || 'pasted-file';
  const imageMime = imageMimeFor(file);
  if (imageMime) {
    if (file.size > MAX_IMAGE_BYTES) throw new Error(`图片「${name}」超过 10MB 上限`);
    const typed = file.type === imageMime ? file : new File([file], name, { type: imageMime });
    const dataUrl = await readFile(typed, 'data-url');
    if (dataUrl.length > MAX_IMAGE_BYTES || !dataUrl.startsWith('data:image/')) {
      throw new Error(`图片「${name}」无法转换为有效的图片数据`);
    }
    return { id: newAttachmentId('image'), kind: 'image', name, mime_type: imageMime, data_url: dataUrl };
  }
  if (isSupportedTextFile(file)) {
    if (file.size > MAX_TEXT_BYTES) throw new Error(`文本附件「${name}」超过 256KB 上限`);
    const text = await readFile(file, 'text');
    if (new TextEncoder().encode(text).length > MAX_TEXT_BYTES) {
      throw new Error(`文本附件「${name}」超过 256KB 上限`);
    }
    return {
      id: newAttachmentId('text'),
      kind: 'text',
      name,
      mime_type: file.type.trim() || (extensionOf(name) === '.json' ? 'application/json' : 'text/plain'),
      text_content: text,
    };
  }
  throw new Error(`不支持的文件类型：${name}`);
}

export interface FilesToAttachmentsResult {
  attachments: ChatAttachment[];
  errors: string[];
}

/** Converts a batch, skipping invalid files and enforcing the per-message cap. */
export async function filesToAttachments(
  files: readonly File[],
  existingCount = 0,
): Promise<FilesToAttachmentsResult> {
  const attachments: ChatAttachment[] = [];
  const errors: string[] = [];
  let count = existingCount;
  for (const file of files) {
    if (count >= MAX_ATTACHMENTS) {
      errors.push(`每条消息最多 ${MAX_ATTACHMENTS} 个附件`);
      break;
    }
    try {
      attachments.push(await fileToAttachment(file));
      count += 1;
    } catch (error) {
      errors.push(error instanceof Error ? error.message : `无法添加附件：${file.name}`);
    }
  }
  return { attachments, errors };
}

function isChatAttachment(value: unknown): value is ChatAttachment {
  if (!value || typeof value !== 'object') return false;
  const record = value as Record<string, unknown>;
  const kind = record.kind;
  if ((kind !== 'image' && kind !== 'text') || typeof record.id !== 'string') return false;
  if (typeof record.name !== 'string' || typeof record.mime_type !== 'string') return false;
  return kind === 'image'
    ? typeof record.data_url === 'string' && record.data_url.length > 0
    : typeof record.text_content === 'string';
}

/** Reads `message.extra.attachments` from a stored `ChatMessage`. */
export function extractMessageAttachments(extra: unknown): ChatAttachment[] {
  if (!extra || typeof extra !== 'object') return [];
  const raw = (extra as Record<string, unknown>).attachments;
  return Array.isArray(raw) ? raw.filter(isChatAttachment) : [];
}
