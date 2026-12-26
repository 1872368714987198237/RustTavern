import { Bot } from 'lucide-react';
import { cn } from '@/shared/lib/cn';
import { Button, type ButtonSize, type ButtonVariant } from '@/shared/ui';
import { useEnsureAssistantTopic } from '../model/useAssistantTopic';

export interface NewAssistantTopicButtonProps {
  size?: ButtonSize;
  variant?: ButtonVariant;
  className?: string;
  onCreated?: () => void;
}

/** One-click `POST /api/v1/assistant/ensure { create_chat: true }` topic entry. */
export function NewAssistantTopicButton({
  size = 'sm',
  variant = 'primary',
  className,
  onCreated,
}: NewAssistantTopicButtonProps) {
  const { createTopic, pending } = useEnsureAssistantTopic();
  return (
    <Button
      size={size}
      variant={variant}
      pending={pending}
      className={cn(className)}
      onClick={() => {
        void createTopic().then((result) => {
          if (result) onCreated?.();
        });
      }}
    >
      <Bot size={16} aria-hidden="true" />
      纯助手新话题
    </Button>
  );
}
