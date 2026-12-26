import { describe, expect, it } from 'vitest';
import type { ChatAttachment } from '@/generated';
import {
  extractMessageAttachments,
  fileToAttachment,
  filesToAttachments,
  isImageFile,
  isSupportedTextFile,
  MAX_ATTACHMENTS,
  MAX_IMAGE_BYTES,
  MAX_TEXT_BYTES,
} from './attachments';

function imageFile(name = 'shot.png', bytes = 4): File {
  return new File([new Uint8Array(bytes)], name, { type: 'image/png' });
}

function textFile(name = 'notes.md', content = '# hello'): File {
  return new File([content], name, { type: 'text/markdown' });
}

describe('attachments helpers', () => {
  it('classifies images and supported text extensions', () => {
    expect(isImageFile(imageFile())).toBe(true);
    expect(isImageFile(new File(['x'], 'photo.webp', { type: '' }))).toBe(true);
    expect(isSupportedTextFile(textFile())).toBe(true);
    expect(isSupportedTextFile(new File(['x'], 'code.rs'))).toBe(true);
    expect(isSupportedTextFile(new File(['x'], 'binary.exe'))).toBe(false);
  });

  it('converts an image file into a base64 data URL attachment', async () => {
    const attachment = await fileToAttachment(imageFile('screen.png'));
    expect(attachment).toMatchObject({
      kind: 'image',
      name: 'screen.png',
      mime_type: 'image/png',
    });
    expect(attachment.id).toBeTruthy();
    expect(attachment.data_url).toMatch(/^data:image\/png;base64,/);
    expect(attachment.text_content).toBeUndefined();
  });

  it('converts supported text files into text_content attachments', async () => {
    const attachment = await fileToAttachment(textFile('notes.md', 'hello world'));
    expect(attachment).toMatchObject({
      kind: 'text',
      name: 'notes.md',
      mime_type: 'text/markdown',
      text_content: 'hello world',
    });
    expect(attachment.data_url).toBeUndefined();
  });

  it('rejects unsupported types and oversized files', async () => {
    await expect(fileToAttachment(new File(['x'], 'archive.zip'))).rejects.toThrow(
      '不支持的文件类型',
    );
    const hugeText = new File([new Uint8Array(MAX_TEXT_BYTES + 1)], 'big.txt', {
      type: 'text/plain',
    });
    await expect(fileToAttachment(hugeText)).rejects.toThrow('256KB');
    const hugeImage = new File([new Uint8Array(MAX_IMAGE_BYTES + 1)], 'huge.png', {
      type: 'image/png',
    });
    await expect(fileToAttachment(hugeImage)).rejects.toThrow('10MB');
  });

  it('caps a batch at eight attachments and collects per-file errors', async () => {
    const files = [
      new File(['x'], 'bad.exe'),
      ...Array.from({ length: MAX_ATTACHMENTS + 1 }, (_item, index) =>
        textFile(`note-${index}.txt`, `body ${index}`),
      ),
    ];
    const result = await filesToAttachments(files, 0);
    expect(result.attachments).toHaveLength(MAX_ATTACHMENTS);
    expect(result.errors[0]).toContain('不支持的文件类型');
    expect(result.errors.at(-1)).toContain('最多 8 个附件');

    const prefilled = await filesToAttachments([textFile('more.txt')], MAX_ATTACHMENTS - 1);
    expect(prefilled.attachments).toHaveLength(1);
    const full = await filesToAttachments([textFile('extra.txt')], MAX_ATTACHMENTS);
    expect(full.attachments).toHaveLength(0);
  });

  it('extracts only valid attachments from message extra', () => {
    const image: ChatAttachment = {
      id: 'img-1',
      kind: 'image',
      name: 'shot.png',
      mime_type: 'image/png',
      data_url: 'data:image/png;base64,AAAA',
    };
    const text: ChatAttachment = {
      id: 'txt-1',
      kind: 'text',
      name: 'notes.txt',
      mime_type: 'text/plain',
      text_content: 'note',
    };
    expect(extractMessageAttachments({ attachments: [image, text, { kind: 'image' }, null] })).toEqual([
      image,
      text,
    ]);
    expect(extractMessageAttachments(undefined)).toEqual([]);
    expect(extractMessageAttachments({ attachments: 'nope' })).toEqual([]);
    expect(extractMessageAttachments({})).toEqual([]);
  });
});
