<script setup lang="ts">
import { onMounted } from 'vue';
import { currentMonitor, getCurrentWindow, PhysicalSize } from '@tauri-apps/api/window';
import AppSidebar from '@/components/AppSidebar.vue';
import AppHeader from '@/components/AppHeader.vue';
import { useAppStore } from '@/stores/app';
import { computeWindowSize } from '@/lib/window';

const store = useAppStore();

function inTauri(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

/**
 * Cửa sổ được khởi tạo ẩn trong tauri.conf.json. Tính kích thước từ work area
 * (đã trừ taskbar) theo physical pixel rồi mới show để không bị giật khung và
 * không bao giờ cao hơn màn hình. finally luôn gọi show() để không kẹt cửa sổ ẩn.
 */
async function revealWindow(): Promise<void> {
  if (!inTauri()) return; // Browser-only dev: không có native window để show.

  let appWindow: ReturnType<typeof getCurrentWindow> | null = null;
  try {
    appWindow = getCurrentWindow();
    const monitor = await currentMonitor();
    if (monitor) {
      const { width, height } = computeWindowSize(monitor.workArea.size, monitor.scaleFactor);
      await appWindow.setSize(new PhysicalSize(width, height));
      await appWindow.center();
    }
  } catch {
    // Giữ width/height/center từ tauri.conf.json.
  } finally {
    try {
      await appWindow?.show();
    } catch {
      // Không nuốt lỗi: store.error sẽ hiển thị nếu IPC lỗi trong lúc refresh.
    }
  }
}

onMounted(() => {
  void (async () => {
    await revealWindow();
    // Đăng ký listener trước khi scan tự động chạy để không mất event completed.
    await store.initScanEvents();
    await store.refresh();

    // Inventory mặc định: registry HKLM/HKCU (+ WOW6432Node) và AppX/MSIX.
    // Picker thư mục chỉ dùng để nhận diện app portable (tab Scanner).
    if (
      inTauri() &&
      store.scanConfig?.quickOnStartup !== false &&
      !store.sessions.some((session) => session.mode === 'quick' && session.status === 'running')
    ) {
      await store.startScan({ mode: 'quick', targets: [] });
    }
  })();
});
</script>

<template>
  <div class="flex h-screen w-screen overflow-hidden bg-background text-foreground">
    <AppSidebar />
    <div class="flex min-w-0 flex-1 flex-col">
      <AppHeader />
      <main class="flex-1 overflow-y-auto p-6">
        <RouterView />
      </main>
    </div>
  </div>
</template>
