import { createRoot, type Root } from 'react-dom/client';
import { BuildVersion } from '../../src/components/BuildVersion';
import type { BuildInfo } from '../../src/lib/build-info';

let root: Root | null = null;

/** Browser-only fictional component fixture; no native bridge is called. */
export function mountBuildVersion(
  element: HTMLElement,
  value: BuildInfo | null,
  reject: boolean,
  options?: {
    updateVersion?: string | null;
    onOpenUpdates?: () => void;
  },
) {
  root?.unmount();
  root = createRoot(element);
  root.render(
    <BuildVersion
      read={() =>
        reject
          ? Promise.reject(new Error('fictional refusal'))
          : Promise.resolve(value)
      }
      updateVersion={options?.updateVersion ?? null}
      onOpenUpdates={options?.onOpenUpdates}
    />,
  );
}
