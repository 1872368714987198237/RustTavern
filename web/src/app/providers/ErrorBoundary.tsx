import { Component, type ErrorInfo, type ReactNode } from 'react';

interface Props {
  children: ReactNode;
}

interface State {
  error: unknown;
}

/** Last line of defence: a broken feature shows a readable error, not a blank page. */
export class ErrorBoundary extends Component<Props, State> {
  override state: State = { error: null };

  static getDerivedStateFromError(error: unknown): State {
    return { error };
  }

  override componentDidCatch(error: unknown, info: ErrorInfo): void {
    console.error('[RustTavern] UI crashed', error, info.componentStack);
  }

  override render(): ReactNode {
    const { error } = this.state;
    if (!error) return this.props.children;
    return (
      <div role="alert" className="grid h-dvh place-items-center bg-canvas px-6 text-fg">
        <div className="glass w-full max-w-md rounded-3xl p-6 text-center shadow-float">
          <h1 className="text-lg font-semibold">页面出错了</h1>
          <p className="mt-2 text-sm break-words text-fg-muted">{error instanceof Error ? error.message : String(error)}</p>
          <div className="mt-5 flex justify-center gap-2">
            <button
              type="button"
              className="h-9 rounded-full border border-line px-4 text-sm font-medium hover:bg-surface-hover"
              onClick={() => this.setState({ error: null })}
            >
              重试
            </button>
            <button
              type="button"
              className="h-9 rounded-full bg-accent px-4 text-sm font-medium text-white hover:bg-accent-hover"
              onClick={() => window.location.reload()}
            >
              重新加载
            </button>
          </div>
        </div>
      </div>
    );
  }
}
