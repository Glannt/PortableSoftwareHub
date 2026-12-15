import { defineStore } from 'pinia';
import { ref } from 'vue';
import { call, type Result } from '@/lib/ipc';
import { portalErrorMessage, type PortalView } from '@/lib/portal';

// Mật khẩu chỉ đi qua tham số của login(); không bao giờ nằm trong state của store.
export const usePortalStore = defineStore('portal', () => {
  const view = ref<PortalView>({ products: [] });
  const busy = ref<string | null>(null);
  const error = ref<string | null>(null);

  async function run(label: string, task: () => Promise<Result<PortalView>>): Promise<boolean> {
    busy.value = label;
    error.value = null;
    try {
      const result = await task();
      if (result.ok) {
        view.value = result.data;
        return true;
      }
      error.value = portalErrorMessage(result.error.code, result.error.message);
      return false;
    } finally {
      busy.value = null;
    }
  }

  const load = () => run('load', () => call<PortalView>('portal_status'));
  const login = (accountId: string, password: string) =>
    run('login', () => call<PortalView>('portal_login', { accountId, password }));
  const logout = () => run('logout', () => call<PortalView>('portal_logout'));
  const refresh = () => run('refresh', () => call<PortalView>('portal_refresh'));
  const install = (productId: string) =>
    run(`install:${productId}`, () => call<PortalView>('portal_install', { productId }));

  async function open(productId: string): Promise<void> {
    error.value = null;
    const result = await call<null>('portal_open', { productId });
    if (!result.ok) error.value = portalErrorMessage(result.error.code, result.error.message);
  }

  return { view, busy, error, load, login, logout, refresh, install, open };
});
