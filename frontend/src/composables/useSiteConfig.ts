// =============================================================================
// 站点品牌参数（site.* 与 support.*）
//
// - 登录前：/api/auth/site-config（只返回 site 模块的公开参数，按租户编码解析）；
// - 登录后：/api/system/configs/public（全部 is_public 参数）。
// 取不到时返回空对象，由调用方回退到 i18n 文案，不阻塞页面渲染。
// =============================================================================
import { computed, type ComputedRef, type Ref } from 'vue';
import { useQuery } from '@tanstack/vue-query';
import { http } from '../api/client';

type SiteConfig = Record<string, string>;

/** 登录后的公开参数（/api/system/configs/public）。 */
export function usePublicSiteConfig(): ComputedRef<SiteConfig> {
  const query = useQuery({
    queryKey: ['site-config', 'public'] as const,
    queryFn: ({ signal }) => http.get<SiteConfig>('/api/system/configs/public', signal),
    staleTime: 5 * 60 * 1000,
    retry: false,
  });
  return computed(() => query.data.value ?? {});
}

/** 登录页的站点参数（匿名可读，仅 site 模块公开项）。 */
export function useLoginSiteConfig(tenant: Ref<string>): ComputedRef<SiteConfig> {
  const query = useQuery({
    queryKey: computed(() => ['site-config', 'login', tenant.value.trim()] as const),
    queryFn: ({ signal }) => {
      const code = tenant.value.trim();
      const qs = code ? `?tenant=${encodeURIComponent(code)}` : '';
      return http.get<SiteConfig>(`/api/auth/site-config${qs}`, signal);
    },
    staleTime: 5 * 60 * 1000,
    retry: false,
  });
  return computed(() => query.data.value ?? {});
}

/** 取参数值，空白视为未配置。 */
export function siteValue(config: SiteConfig, key: string): string | undefined {
  const value = config[key]?.trim();
  return value ? value : undefined;
}
