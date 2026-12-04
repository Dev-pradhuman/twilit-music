import { Component, type ReactNode } from "react";
import { AlertTriangle, RotateCcw } from "lucide-react";

export interface ErrorFallbackProps {
  message: string;
  onReload: () => void;
}

export function ErrorFallback({ message, onReload }: ErrorFallbackProps) {
  return (
    <div
      role="alert"
      className="flex h-screen w-screen flex-col items-center justify-center bg-[#09090b] px-6 text-center text-zinc-100"
    >
      <div className="w-full max-w-md rounded-2xl border border-rose-500/30 bg-[#111115] p-6 shadow-2xl">
        <div className="mx-auto flex h-12 w-12 items-center justify-center rounded-xl bg-rose-500/15 text-rose-400">
          <AlertTriangle className="h-6 w-6" />
        </div>
        <h1 className="mt-4 text-base font-semibold text-white">
          Interface encountered an unexpected error
        </h1>
        <p className="mt-2 rounded-lg border border-white/[0.06] bg-[#18181d] px-3 py-2 font-mono text-xs break-words text-rose-200">
          {message}
        </p>
        <p className="mt-3 text-xs text-zinc-400">
          Your Rust audio engine and SQLite library remain intact. Reload the
          interface to recover cleanly.
        </p>
        <button
          type="button"
          onClick={onReload}
          className="mt-5 inline-flex h-9 items-center gap-2 rounded-lg bg-violet-500 px-4 text-xs font-semibold text-white transition-colors hover:bg-violet-400"
        >
          <RotateCcw className="h-3.5 w-3.5" />
          Reload Interface
        </button>
      </div>
    </div>
  );
}

interface ErrorBoundaryState {
  hasError: boolean;
  errorMessage: string;
}

export class ErrorBoundary extends Component<
  { children: ReactNode },
  ErrorBoundaryState
> {
  constructor(props: { children: ReactNode }) {
    super(props);
    this.state = { hasError: false, errorMessage: "" };
  }

  static getDerivedStateFromError(error: unknown): ErrorBoundaryState {
    const msg =
      error instanceof Error
        ? error.message
        : typeof error === "string"
          ? error
          : "Unexpected UI exception";
    return {
      hasError: true,
      errorMessage: msg.length > 0 ? msg : "Unexpected UI exception",
    };
  }

  override componentDidCatch() {
    // State transition is captured via getDerivedStateFromError; keep handler silent offline.
  }

  private readonly handleReload = () => {
    this.setState({ hasError: false, errorMessage: "" });
    window.location.reload();
  };

  override render() {
    if (this.state.hasError) {
      return (
        <ErrorFallback
          message={this.state.errorMessage}
          onReload={this.handleReload}
        />
      );
    }
    return this.props.children;
  }
}
