<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { Download, ExternalLink, LogOut, RefreshCw } from 'lucide-vue-next';
import { usePortalStore } from '@/stores/portal';
import { formatExpiry, productActions, type ProductAction } from '@/lib/portal';
import Card from '@/components/ui/Card.vue';
import Button from '@/components/ui/Button.vue';
import Badge from '@/components/ui/Badge.vue';

const store = usePortalStore();
const accountId = ref('');
const password = ref('');
const signedIn = computed(() => Boolean(store.view.accountId));

onMounted(() => {
  void store.load();
});

async function submit(): Promise<void> {
  if (store.busy || !accountId.value || !password.value) return;
  const secret = password.value;
  // Xóa mật khẩu khỏi form ngay khi gửi, thành công hay không.
  password.value = '';
  await store.login(accountId.value, secret);
}

const actionLabel: Record<ProductAction, string> = {
  install: 'Cài',
  update: 'Cập nhật',
  open: 'Mở',
};

function act(action: ProductAction, productId: string): void {
  if (action === 'open') void store.open(productId);
  else void store.install(productId);
}
</script>

<template>
  <div class="space-y-6">
    <div>
      <h2 class="text-2xl font-semibold tracking-tight">Ứng dụng</h2>
      <p class="mt-1 text-sm text-muted-foreground">
        Đăng nhập một lần để giao giấy phép cho các ứng dụng đã cài, cài và mở ứng dụng từ bản
        phát hành đã ký. Hub chỉ kết nối tới máy chủ cấp phép và địa chỉ có trong tài liệu đã ký.
      </p>
    </div>

    <p
      v-if="store.error"
      role="alert"
      class="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-sm text-destructive"
    >
      {{ store.error }}
    </p>

    <Card v-if="!signedIn">
      <form class="max-w-sm space-y-3" @submit.prevent="submit">
        <h3 class="font-semibold">Đăng nhập</h3>
        <label class="block space-y-1 text-sm">
          <span>Tài khoản</span>
          <input
            v-model.trim="accountId"
            autocomplete="username"
            required
            class="h-9 w-full rounded-md border border-input bg-transparent px-3"
          />
        </label>
        <label class="block space-y-1 text-sm">
          <span>Mật khẩu</span>
          <input
            v-model="password"
            type="password"
            autocomplete="current-password"
            required
            class="h-9 w-full rounded-md border border-input bg-transparent px-3"
          />
        </label>
        <Button type="submit" :disabled="Boolean(store.busy)">
          {{ store.busy === 'login' ? 'Đang đăng nhập…' : 'Đăng nhập' }}
        </Button>
      </form>
    </Card>

    <Card v-else>
      <div class="flex flex-wrap items-center justify-between gap-4">
        <div>
          <p class="font-semibold">{{ store.view.displayName }} · {{ store.view.accountId }}</p>
          <p class="text-sm text-muted-foreground">
            Phiên hết hạn: {{ formatExpiry(store.view.expiresAt) }}
          </p>
        </div>
        <div class="flex gap-2">
          <Button variant="outline" :disabled="Boolean(store.busy)" @click="store.refresh()">
            <RefreshCw class="h-4 w-4" aria-hidden="true" />
            {{ store.busy === 'refresh' ? 'Đang làm mới…' : 'Làm mới' }}
          </Button>
          <Button variant="ghost" :disabled="Boolean(store.busy)" @click="store.logout()">
            <LogOut class="h-4 w-4" aria-hidden="true" />
            Đăng xuất
          </Button>
        </div>
      </div>
      <p class="mt-3 text-xs text-muted-foreground">
        Đăng xuất Hub không đăng xuất các ứng dụng đã mở; mỗi ứng dụng đăng xuất riêng.
      </p>
    </Card>

    <Card :padded="false">
      <table class="w-full text-sm">
        <thead class="border-b border-border text-left text-muted-foreground">
          <tr>
            <th class="px-5 py-3 font-medium">Ứng dụng</th>
            <th class="px-5 py-3 font-medium">Đã cài</th>
            <th class="px-5 py-3 font-medium">Mới nhất</th>
            <th class="px-5 py-3 text-right font-medium">Thao tác</th>
          </tr>
        </thead>
        <tbody>
          <tr v-if="store.view.products.length === 0">
            <td colspan="4" class="px-5 py-6 text-center text-muted-foreground">
              Chưa có danh mục ứng dụng. Hãy đăng nhập để tải danh mục.
            </td>
          </tr>
          <tr
            v-for="product in store.view.products"
            :key="product.id"
            class="border-b border-border last:border-0"
          >
            <td class="px-5 py-3 font-medium">{{ product.displayName }}</td>
            <td class="px-5 py-3">
              <Badge v-if="product.installedVersion" variant="secondary">
                {{ product.installedVersion }}
              </Badge>
              <span v-else class="text-muted-foreground">Chưa cài</span>
            </td>
            <td class="px-5 py-3">{{ product.latestVersion ?? '—' }}</td>
            <td class="px-5 py-3">
              <div class="flex justify-end gap-2">
                <span
                  v-if="store.busy === `install:${product.id}`"
                  class="text-muted-foreground"
                  aria-live="polite"
                >
                  Đang cài…
                </span>
                <template v-else>
                  <Button
                    v-for="action in productActions(product)"
                    :key="action"
                    size="sm"
                    :variant="action === 'open' ? 'default' : 'outline'"
                    :disabled="Boolean(store.busy)"
                    @click="act(action, product.id)"
                  >
                    <Download v-if="action !== 'open'" class="h-4 w-4" aria-hidden="true" />
                    <ExternalLink v-else class="h-4 w-4" aria-hidden="true" />
                    {{ actionLabel[action] }}
                  </Button>
                </template>
              </div>
            </td>
          </tr>
        </tbody>
      </table>
    </Card>
  </div>
</template>
