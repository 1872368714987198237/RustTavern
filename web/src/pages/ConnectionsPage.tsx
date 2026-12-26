import { ConnectionsPanel } from '@/features/connections';
import { PageFrame } from '@/shared/ui';

/** API connections page: Custom formats, endpoint/model and token calibration. */
export default function ConnectionsPage() {
  return (
    <PageFrame title="API 连接" description="模型服务商、连接与状态">
      <ConnectionsPanel />
    </PageFrame>
  );
}
