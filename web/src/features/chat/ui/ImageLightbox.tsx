import { useEffect } from 'react';
import { createPortal } from 'react-dom';
import { X } from 'lucide-react';

export interface LightboxImage {
  src: string;
  alt: string;
}

export interface ImageLightboxProps {
  image: LightboxImage | null;
  onClose: () => void;
}

/** Fullscreen image preview (portaled out of virtualized rows): Esc or backdrop closes. */
export function ImageLightbox({ image, onClose }: ImageLightboxProps) {
  useEffect(() => {
    if (!image) return;
    function onKeyDown(event: KeyboardEvent) {
      if (event.key === 'Escape') onClose();
    }
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [image, onClose]);

  if (!image) return null;

  return createPortal(
    <div
      role="dialog"
      aria-modal="true"
      aria-label="图片预览"
      className="fixed inset-0 z-(--z-modal) grid place-items-center bg-black/85 p-4"
      onClick={onClose}
    >
      <button
        type="button"
        aria-label="关闭图片预览"
        onClick={onClose}
        className="glass absolute top-[calc(1rem+var(--safe-top))] right-4 grid size-10 place-items-center rounded-full text-fg hover:bg-white/10"
      >
        <X size={18} aria-hidden="true" />
      </button>
      <img
        src={image.src}
        alt={image.alt}
        onClick={(event) => event.stopPropagation()}
        className="max-h-[88dvh] max-w-full rounded-2xl object-contain shadow-float"
      />
    </div>,
    document.body,
  );
}
