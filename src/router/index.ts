import { createRouter, createWebHashHistory } from 'vue-router';

export const router = createRouter({
  history: createWebHashHistory(),
  routes: [
    { path: '/', name: 'dashboard', component: () => import('@/views/DashboardView.vue') },
    { path: '/inventory', name: 'inventory', component: () => import('@/views/InventoryView.vue') },
    { path: '/scan', name: 'scan', component: () => import('@/views/ScanView.vue') },
    { path: '/updates', name: 'updates', component: () => import('@/views/UpdateView.vue') },
    { path: '/apps', name: 'apps', component: () => import('@/views/AppsView.vue') },
    { path: '/discover', name: 'discover', component: () => import('@/views/DiscoverView.vue') },
    { path: '/settings', name: 'settings', component: () => import('@/views/SettingsView.vue') },
  ],
});
