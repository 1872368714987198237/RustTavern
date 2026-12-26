import { SettingsPanel } from '@/features/settings';
import { PageFrame } from '@/shared/ui';

/** Settings page: statusbar runtime, generation/display switches, variables and status. */
export default function SettingsPage() {
  return (
    <PageFrame title="设置" description="偏好会保存在这台设备的浏览器里，其余设置保存在服务端">
      <SettingsPanel />
    </PageFrame>
  );
}
