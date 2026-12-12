// =============================================================================
// 分页响应共享类型（唯一定义，禁止各页面重复声明）。
//
// 与后端 ApiResponse<PageResult<T>> 对应：data 为当页行，page 为分页元信息。
// 生成类型（types/api.d.ts）中的同名 schema 若存在，以后端契约为准同步本文件。
// =============================================================================

/** 服务端分页结果。 */
export interface PageResult<T> {
  data: T[];
  page: { page: number; size: number; total: number; hasNext: boolean };
}
