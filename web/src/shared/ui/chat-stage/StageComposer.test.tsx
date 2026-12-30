import { useState } from 'react';
import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { StageComposer } from './StageComposer';

function ControlledComposer({
  onSend,
  streaming = false,
}: {
  onSend: (text: string) => void;
  streaming?: boolean;
}) {
  const [value, setValue] = useState('');
  return (
    <StageComposer
      status={streaming ? 'streaming' : 'idle'}
      value={value}
      onValueChange={(next) => setValue(next)}
      onSend={(text) => {
        setValue('');
        onSend(text);
      }}
    />
  );
}

function hasNonZeroHeight(input: HTMLElement): boolean {
  const height = Number.parseFloat(input.style.height || input.style.minHeight);
  return Number.isFinite(height) && height >= 44;
}

describe('StageComposer mobile IME regressions', () => {
  it('survives select-all delete (change and composition) and immediately retypes Chinese text', () => {
    const onSend = vi.fn();
    const { rerender } = render(<ControlledComposer onSend={onSend} />);
    const input = screen.getByRole('textbox', { name: '输入消息' }) as HTMLTextAreaElement;
    input.focus();
    expect(input).toHaveFocus();
    expect(hasNonZeroHeight(input)).toBe(true);

    // 1. Compose Chinese text.
    fireEvent.compositionStart(input);
    fireEvent.change(input, { target: { value: '你好' } });
    fireEvent.compositionEnd(input);
    expect(input).toHaveValue('你好');
    expect(input).toBeEnabled();
    expect(input).toHaveFocus();

    // 2. Select-all and delete outside composition.
    fireEvent.change(input, { target: { value: '' } });
    expect(input).toHaveValue('');
    expect(input).toBeInTheDocument();
    expect(input).toBeEnabled();
    expect(input).toHaveFocus();
    expect(hasNonZeroHeight(input)).toBe(true);

    // 3. Select-all and delete *during* composition.
    fireEvent.compositionStart(input);
    fireEvent.change(input, { target: { value: '临时输入' } });
    fireEvent.change(input, { target: { value: '' } });
    fireEvent.compositionEnd(input);
    expect(input).toHaveValue('');
    expect(input).toBeInTheDocument();
    expect(input).toBeEnabled();
    expect(input).toHaveFocus();
    expect(hasNonZeroHeight(input)).toBe(true);

    // 4. Immediately type Chinese again in a fresh IME composition.
    fireEvent.compositionStart(input);
    fireEvent.change(input, { target: { value: '你好' } });
    // Enter during composition (or keyCode 229) must not send.
    fireEvent.keyDown(input, { key: 'Enter', keyCode: 229 });
    expect(onSend).not.toHaveBeenCalled();
    fireEvent.compositionEnd(input);
    expect(input).toHaveValue('你好');

    // The textarea stays mounted, enabled and focused; no remount key change.
    expect(screen.getByRole('textbox', { name: '输入消息' })).toBe(input);
    expect(input).toBeEnabled();
    expect(input).toHaveFocus();
    expect(hasNonZeroHeight(input)).toBe(true);

    // 5. Normal Enter submits the retyped text cleanly.
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(onSend).toHaveBeenCalledTimes(1);
    expect(onSend).toHaveBeenCalledWith('你好');
    expect(input).toHaveValue('');

    rerender(<ControlledComposer onSend={onSend} streaming />);
    expect(screen.getByRole('textbox', { name: '输入消息' })).toBeEnabled();
  });

  it('stays enabled while streaming and never unmounts the textarea', () => {
    const onSend = vi.fn();
    const { rerender } = render(<StageComposer status="streaming" onSend={onSend} />);
    const input = screen.getByRole('textbox', { name: '输入消息' }) as HTMLTextAreaElement;
    expect(input).toBeEnabled();
    expect(input).not.toBeDisabled();

    fireEvent.change(input, { target: { value: '下一句' } });
    expect(input).toHaveValue('下一句');
    expect(input.style.height).not.toBe('0px');

    // While streaming, Enter is guarded inside submit and does not send.
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(onSend).not.toHaveBeenCalled();

    rerender(<StageComposer status="idle" onSend={onSend} />);
    expect(screen.getByRole('textbox', { name: '输入消息' })).toBe(input);
    expect(input).toHaveValue('下一句');
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(onSend).toHaveBeenCalledWith('下一句');
  });
});
