// 布局级导航状态。仅保留本次登录的菜单路径，不保存查询参数、表单或服务端数据。
import { computed, inject, provide, ref, watch, type InjectionKey, type Ref } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import type { MenuNode } from '../../components/layout/menu';
import { useSession, hasPerm } from '../../stores/session';
import { menuPages } from './navigation';

const workspace: InjectionKey<ReturnType<typeof createWorkspace>> = Symbol('workspace');

/** 菜单本地化或权限变化时重新生成展示项；登录身份变化时立即丢弃旧路径。 */
function createWorkspace(menus: Ref<MenuNode[]>) {
  const { currentUser } = useSession();
  const route = useRoute();
  const router = useRouter();
  const pinned = ref<string[]>([]);
  const recent = ref<string[]>([]);
  const pages = computed(() => menuPages(menus.value).filter(item => {
    if (!currentUser.value || !item.path.startsWith('/') || item.path.startsWith('//')) return false;
    const dest = router.resolve(item.path);
    const perm = dest.meta.perm;
    return !!dest.name && dest.path === item.path && (typeof perm !== 'string' || hasPerm(perm));
  }));
  const index = computed(() => new Map(pages.value.map(item => [item.path, item])));
  const favorites = computed(() => pinned.value.flatMap(path => index.value.get(path) ?? []));
  const current = computed(() => route.path !== '/' && index.value.has(route.path));
  const starred = computed(() => pinned.value.includes(route.path));
  watch(currentUser, () => { recent.value = []; pinned.value = []; }, { flush: 'sync' });
  watch([index, () => route.path], ([items, path]) => {
    pinned.value = pinned.value.filter(p => items.has(p));
    const rest = recent.value.filter(p => p !== path && items.has(p));
    recent.value = (items.has(path) ? [path, ...rest] : rest).slice(0, 5);
  }, { immediate: true });
  // 仅允许收藏当前可见的叶子，不把详情参数或一次性 create 动作带入收藏。
  function toggleStar() {
    if (!current.value) return;
    pinned.value = starred.value ? pinned.value.filter(p => p !== route.path) : [route.path, ...pinned.value];
  }
  return { pages, recent, favorites, current, starred, toggleStar };
}

/** 在后台布局内提供导航索引；参数为当前会话的本地化菜单，随布局卸载销毁。 */
export function provideWorkspace(menus: Ref<MenuNode[]>) {
  provide(workspace, createWorkspace(menus));
}

/** 读取布局中的同一份导航与收藏状态；非布局页面误用时明确报错。 */
export function useWorkspace() {
  const state = inject(workspace);
  if (!state) throw new Error('Workspace layout is required');
  return state;
}
