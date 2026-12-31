-- =============================================================================
-- seed-demo.sql —— 把本地开发库重置为一套贴近真实业务的中文演示数据
--
-- 用途：
--   1. 软删历史上冒烟/集成测试留下的英文遗留数据（Smoke/Matrix/Imported/mx_* 等）；
--   2. 写入中文组织架构、员工账号、角色授权、岗位、公告、客户/联系人/商机/合同/回款、
--      跟进记录与下一次联系、演示条目与参数配置，便于在页面上做真实感更强的功能测试。
--
-- 边界：仅限本地开发/测试库；admin 账号与系统菜单、字典、审计日志等系统种子保持不变。
--       覆盖组织/用户/角色/岗位/公告/配置/演示条目与 CRM 客户~回款~跟进记录；
--       审批单与文件附件需按需另行补充。`demo` 插件未启用（DISABLED_PLUGINS=demo）时
--       自动跳过演示条目写入，其余内容照常执行。
-- 说明：演示账号密码哈希复用 admin 的密码（本地默认 admin123456）；CRM 手机号/邮箱
--       先按明文写入，随后调用 /api/crm/sensitive/backfill 由应用加密并生成盲索引。
-- 执行：psql "$DATABASE_URL" -f scripts/seed-demo.sql
-- =============================================================================

\set ON_ERROR_STOP on

BEGIN;

SELECT set_config('app.tenant_id', (SELECT id::text FROM sys.sys_tenant WHERE code = 'default' LIMIT 1), true);

DO $$
DECLARE
    v_tid       uuid;
    v_admin     uuid;
    v_pwd       text;
    -- 部门
    d_zjb uuid; d_sales uuid; d_north uuid; d_east uuid; d_south uuid;
    d_mkt uuid; d_svc uuid; d_fin uuid; d_tech uuid; d_plat uuid;
    d_fe uuid; d_qa uuid; d_hr uuid; d_admin uuid;
    -- 用户
    u_zhangwei uuid; u_wangfang uuid; u_lijing uuid; u_liuyang uuid;
    u_chenjie uuid; u_zhaomin uuid; u_huanglei uuid; u_zhouqiang uuid;
    u_luohui uuid; u_wuting uuid; u_xusong uuid; u_sunli uuid;
    u_maqiang uuid; u_zhudan uuid; u_huyan uuid; u_linhao uuid;
    u_guoyu uuid; u_shenmeng uuid; u_hejuan uuid; u_hanbing uuid;
    -- 角色
    r_director uuid; r_sales_mgr uuid; r_sales_rep uuid; r_fin_mgr uuid;
    r_fin_staff uuid; r_svc_mgr uuid; r_svc_staff uuid; r_mkt uuid;
    r_hr uuid; r_viewer uuid;
BEGIN
    SELECT id INTO v_tid FROM sys.sys_tenant WHERE code = 'default' LIMIT 1;
    IF v_tid IS NULL THEN
        RAISE EXCEPTION '未找到 default 租户，请先启动一次服务完成初始化';
    END IF;
    SELECT id, password_hash INTO v_admin, v_pwd
    FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'admin' AND deleted_at IS NULL;
    IF v_admin IS NULL THEN
        RAISE EXCEPTION '未找到 admin 账号，请先启动一次服务完成初始化';
    END IF;

    -- ================= 1. 清理历史测试遗留数据（软删） =================
    UPDATE sys.sys_user SET deleted_at = now()
    WHERE tenant_id = v_tid AND deleted_at IS NULL AND id <> v_admin;
    DELETE FROM sys.sys_user_role;
    DELETE FROM sys.sys_user_post;
    DELETE FROM sys.sys_role_dept;
    DELETE FROM sys.sys_role_permission;
    DELETE FROM sys.sys_session WHERE user_id <> v_admin;

    UPDATE sys.sys_role   SET deleted_at = now() WHERE tenant_id = v_tid AND deleted_at IS NULL;
    UPDATE sys.sys_dept   SET deleted_at = now() WHERE tenant_id = v_tid AND deleted_at IS NULL;
    UPDATE sys.sys_post   SET deleted_at = now() WHERE tenant_id = v_tid AND deleted_at IS NULL;
    UPDATE sys.sys_notice SET deleted_at = now() WHERE tenant_id = v_tid AND deleted_at IS NULL;
    UPDATE sys.sys_file   SET deleted_at = now() WHERE tenant_id = v_tid AND deleted_at IS NULL;
    UPDATE sys.sys_dict_type SET deleted_at = now()
    WHERE tenant_id = v_tid AND deleted_at IS NULL AND code LIKE 'smoke\_%';
    DELETE FROM sys.sys_dict_item WHERE tenant_id = v_tid AND type_code LIKE 'smoke\_%';
    -- 重复执行时先软删本脚本写入的站点参数，避开 uq_sys_config_key（仅约束未删除行）。
    UPDATE sys.sys_config SET deleted_at = now()
    WHERE tenant_id = v_tid AND deleted_at IS NULL
      AND (key LIKE 'smoke.%' OR key IN ('site.subtitle', 'site.copyright', 'support.hotline'));

    IF to_regclass('demo.demo_item') IS NOT NULL THEN
        UPDATE demo.demo_item SET deleted_at = now() WHERE tenant_id = v_tid AND deleted_at IS NULL;
    END IF;

    UPDATE crm.activity    SET deleted_at = now() WHERE tenant_id = v_tid AND deleted_at IS NULL;
    UPDATE crm.payment     SET deleted_at = now() WHERE tenant_id = v_tid AND deleted_at IS NULL;
    UPDATE crm.contract    SET deleted_at = now() WHERE tenant_id = v_tid AND deleted_at IS NULL;
    UPDATE crm.opportunity SET deleted_at = now() WHERE tenant_id = v_tid AND deleted_at IS NULL;
    UPDATE crm.contact     SET deleted_at = now() WHERE tenant_id = v_tid AND deleted_at IS NULL;
    UPDATE crm.customer    SET deleted_at = now() WHERE tenant_id = v_tid AND deleted_at IS NULL;
    DELETE FROM crm.payment_daily WHERE tenant_id = v_tid;
    DELETE FROM crm.opportunity_stage_history WHERE tenant_id = v_tid;

    -- ================= 2. 组织架构 =================
    INSERT INTO sys.sys_dept (id, tenant_id, parent_id, name, sort, created_at)
    VALUES (gen_random_uuid(), v_tid, NULL, '总经办', 10, now()) RETURNING id INTO d_zjb;

    INSERT INTO sys.sys_dept (id, tenant_id, parent_id, name, sort, created_at)
    VALUES (gen_random_uuid(), v_tid, d_zjb, '销售部', 20, now()) RETURNING id INTO d_sales;
    INSERT INTO sys.sys_dept (id, tenant_id, parent_id, name, sort, created_at)
    VALUES (gen_random_uuid(), v_tid, d_sales, '华北销售大区', 21, now()) RETURNING id INTO d_north;
    INSERT INTO sys.sys_dept (id, tenant_id, parent_id, name, sort, created_at)
    VALUES (gen_random_uuid(), v_tid, d_sales, '华东销售大区', 22, now()) RETURNING id INTO d_east;
    INSERT INTO sys.sys_dept (id, tenant_id, parent_id, name, sort, created_at)
    VALUES (gen_random_uuid(), v_tid, d_sales, '华南销售大区', 23, now()) RETURNING id INTO d_south;

    INSERT INTO sys.sys_dept (id, tenant_id, parent_id, name, sort, created_at)
    VALUES (gen_random_uuid(), v_tid, d_zjb, '市场部', 30, now()) RETURNING id INTO d_mkt;
    INSERT INTO sys.sys_dept (id, tenant_id, parent_id, name, sort, created_at)
    VALUES (gen_random_uuid(), v_tid, d_zjb, '客户服务部', 40, now()) RETURNING id INTO d_svc;
    INSERT INTO sys.sys_dept (id, tenant_id, parent_id, name, sort, created_at)
    VALUES (gen_random_uuid(), v_tid, d_zjb, '财务部', 50, now()) RETURNING id INTO d_fin;
    INSERT INTO sys.sys_dept (id, tenant_id, parent_id, name, sort, created_at)
    VALUES (gen_random_uuid(), v_tid, d_zjb, '技术研发部', 60, now()) RETURNING id INTO d_tech;
    INSERT INTO sys.sys_dept (id, tenant_id, parent_id, name, sort, created_at)
    VALUES (gen_random_uuid(), v_tid, d_tech, '平台研发组', 61, now()) RETURNING id INTO d_plat;
    INSERT INTO sys.sys_dept (id, tenant_id, parent_id, name, sort, created_at)
    VALUES (gen_random_uuid(), v_tid, d_tech, '前端研发组', 62, now()) RETURNING id INTO d_fe;
    INSERT INTO sys.sys_dept (id, tenant_id, parent_id, name, sort, created_at)
    VALUES (gen_random_uuid(), v_tid, d_tech, '测试与质量组', 63, now()) RETURNING id INTO d_qa;
    INSERT INTO sys.sys_dept (id, tenant_id, parent_id, name, sort, created_at)
    VALUES (gen_random_uuid(), v_tid, d_zjb, '人力资源部', 70, now()) RETURNING id INTO d_hr;
    INSERT INTO sys.sys_dept (id, tenant_id, parent_id, name, sort, created_at)
    VALUES (gen_random_uuid(), v_tid, d_zjb, '行政部', 80, now()) RETURNING id INTO d_admin;

    -- ================= 3. 用户 =================
    UPDATE sys.sys_user
    SET dept_id = d_zjb, email = 'admin@zhuocai.cn', phone = '13800000001', updated_at = now()
    WHERE id = v_admin;

    INSERT INTO sys.sys_user
        (id, tenant_id, username, display_name, password_hash, email, phone, status, dept_id, created_at, created_by)
    VALUES
        (gen_random_uuid(), v_tid, 'zhangwei', '张伟', v_pwd, 'zhangwei@zhuocai.cn', '13801112201', 'active', d_sales, now() - interval '420 days', v_admin),
        (gen_random_uuid(), v_tid, 'wangfang', '王芳', v_pwd, 'wangfang@zhuocai.cn', '13801112202', 'active', d_north, now() - interval '380 days', v_admin),
        (gen_random_uuid(), v_tid, 'lijing', '李静', v_pwd, 'lijing@zhuocai.cn', '13801112203', 'active', d_east, now() - interval '360 days', v_admin),
        (gen_random_uuid(), v_tid, 'liuyang', '刘洋', v_pwd, 'liuyang@zhuocai.cn', '13801112204', 'active', d_south, now() - interval '350 days', v_admin),
        (gen_random_uuid(), v_tid, 'chenjie', '陈杰', v_pwd, 'chenjie@zhuocai.cn', '13801112205', 'active', d_north, now() - interval '300 days', v_admin),
        (gen_random_uuid(), v_tid, 'zhaomin', '赵敏', v_pwd, 'zhaomin@zhuocai.cn', '13801112206', 'active', d_east, now() - interval '280 days', v_admin),
        (gen_random_uuid(), v_tid, 'huanglei', '黄磊', v_pwd, 'huanglei@zhuocai.cn', '13801112207', 'active', d_south, now() - interval '260 days', v_admin),
        (gen_random_uuid(), v_tid, 'zhouqiang', '周强', v_pwd, 'zhouqiang@zhuocai.cn', '13801112208', 'active', d_mkt, now() - interval '240 days', v_admin),
        (gen_random_uuid(), v_tid, 'luohui', '罗辉', v_pwd, 'luohui@zhuocai.cn', '13801112209', 'active', d_mkt, now() - interval '120 days', v_admin),
        (gen_random_uuid(), v_tid, 'wuting', '吴婷', v_pwd, 'wuting@zhuocai.cn', '13801112210', 'active', d_svc, now() - interval '320 days', v_admin),
        (gen_random_uuid(), v_tid, 'xusong', '徐松', v_pwd, 'xusong@zhuocai.cn', '13801112211', 'active', d_svc, now() - interval '150 days', v_admin),
        (gen_random_uuid(), v_tid, 'sunli', '孙丽', v_pwd, 'sunli@zhuocai.cn', '13801112212', 'active', d_fin, now() - interval '400 days', v_admin),
        (gen_random_uuid(), v_tid, 'maqiang', '马强', v_pwd, 'maqiang@zhuocai.cn', '13801112213', 'active', d_fin, now() - interval '210 days', v_admin),
        (gen_random_uuid(), v_tid, 'zhudan', '朱丹', v_pwd, 'zhudan@zhuocai.cn', '13801112214', 'active', d_hr, now() - interval '340 days', v_admin),
        (gen_random_uuid(), v_tid, 'huyan', '胡艳', v_pwd, 'huyan@zhuocai.cn', '13801112215', 'active', d_admin, now() - interval '190 days', v_admin),
        (gen_random_uuid(), v_tid, 'linhao', '林浩', v_pwd, 'linhao@zhuocai.cn', '13801112216', 'active', d_tech, now() - interval '410 days', v_admin),
        (gen_random_uuid(), v_tid, 'guoyu', '郭宇', v_pwd, 'guoyu@zhuocai.cn', '13801112217', 'active', d_plat, now() - interval '230 days', v_admin),
        (gen_random_uuid(), v_tid, 'shenmeng', '沈梦', v_pwd, 'shenmeng@zhuocai.cn', '13801112218', 'active', d_fe, now() - interval '180 days', v_admin),
        (gen_random_uuid(), v_tid, 'hejuan', '何娟', v_pwd, 'hejuan@zhuocai.cn', '13801112219', 'active', d_qa, now() - interval '160 days', v_admin),
        (gen_random_uuid(), v_tid, 'hanbing', '韩冰', v_pwd, 'hanbing@zhuocai.cn', '13801112220', 'disabled', d_south, now() - interval '330 days', v_admin);

    SELECT id INTO u_zhangwei FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'zhangwei' AND deleted_at IS NULL;
    SELECT id INTO u_wangfang FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'wangfang' AND deleted_at IS NULL;
    SELECT id INTO u_lijing   FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'lijing'   AND deleted_at IS NULL;
    SELECT id INTO u_liuyang  FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'liuyang'  AND deleted_at IS NULL;
    SELECT id INTO u_chenjie  FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'chenjie'  AND deleted_at IS NULL;
    SELECT id INTO u_zhaomin  FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'zhaomin'  AND deleted_at IS NULL;
    SELECT id INTO u_huanglei FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'huanglei' AND deleted_at IS NULL;
    SELECT id INTO u_zhouqiang FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'zhouqiang' AND deleted_at IS NULL;
    SELECT id INTO u_luohui   FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'luohui'   AND deleted_at IS NULL;
    SELECT id INTO u_wuting   FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'wuting'   AND deleted_at IS NULL;
    SELECT id INTO u_xusong   FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'xusong'   AND deleted_at IS NULL;
    SELECT id INTO u_sunli    FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'sunli'    AND deleted_at IS NULL;
    SELECT id INTO u_maqiang  FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'maqiang'  AND deleted_at IS NULL;
    SELECT id INTO u_zhudan   FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'zhudan'   AND deleted_at IS NULL;
    SELECT id INTO u_huyan    FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'huyan'    AND deleted_at IS NULL;
    SELECT id INTO u_linhao   FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'linhao'   AND deleted_at IS NULL;
    SELECT id INTO u_guoyu    FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'guoyu'    AND deleted_at IS NULL;
    SELECT id INTO u_shenmeng FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'shenmeng' AND deleted_at IS NULL;
    SELECT id INTO u_hejuan   FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'hejuan'   AND deleted_at IS NULL;
    SELECT id INTO u_hanbing  FROM sys.sys_user WHERE tenant_id = v_tid AND username = 'hanbing'  AND deleted_at IS NULL;

    UPDATE sys.sys_dept SET leader_id = v_admin     WHERE id = d_zjb;
    UPDATE sys.sys_dept SET leader_id = u_zhangwei  WHERE id = d_sales;
    UPDATE sys.sys_dept SET leader_id = u_wangfang  WHERE id = d_north;
    UPDATE sys.sys_dept SET leader_id = u_lijing    WHERE id = d_east;
    UPDATE sys.sys_dept SET leader_id = u_liuyang   WHERE id = d_south;
    UPDATE sys.sys_dept SET leader_id = u_zhouqiang WHERE id = d_mkt;
    UPDATE sys.sys_dept SET leader_id = u_wuting    WHERE id = d_svc;
    UPDATE sys.sys_dept SET leader_id = u_sunli     WHERE id = d_fin;
    UPDATE sys.sys_dept SET leader_id = u_linhao    WHERE id = d_tech;
    UPDATE sys.sys_dept SET leader_id = u_guoyu     WHERE id = d_plat;
    UPDATE sys.sys_dept SET leader_id = u_shenmeng  WHERE id = d_fe;
    UPDATE sys.sys_dept SET leader_id = u_hejuan    WHERE id = d_qa;
    UPDATE sys.sys_dept SET leader_id = u_zhudan    WHERE id = d_hr;
    UPDATE sys.sys_dept SET leader_id = u_huyan     WHERE id = d_admin;

    -- ================= 4. 岗位 =================
    INSERT INTO sys.sys_post (id, tenant_id, code, name, sort, status, remark, created_at)
    VALUES
        (gen_random_uuid(), v_tid, 'ceo', '总经理', 10, 'active', '全面负责公司经营管理', now()),
        (gen_random_uuid(), v_tid, 'sales_director', '销售总监', 20, 'active', '统筹全国销售体系与大客户管理', now()),
        (gen_random_uuid(), v_tid, 'sales_manager', '销售经理', 30, 'active', '负责所辖大区销售团队与业绩目标', now()),
        (gen_random_uuid(), v_tid, 'sales_rep', '销售专员', 40, 'active', '负责客户开发、商机跟进与合同签订', now()),
        (gen_random_uuid(), v_tid, 'marketing_specialist', '市场专员', 50, 'active', '负责市场活动、品牌推广与线索获取', now()),
        (gen_random_uuid(), v_tid, 'service_manager', '客服主管', 60, 'active', '负责客户服务团队与客户关系维护', now()),
        (gen_random_uuid(), v_tid, 'service_rep', '客服专员', 70, 'active', '负责客户咨询、回访与资料维护', now()),
        (gen_random_uuid(), v_tid, 'finance_manager', '财务经理', 80, 'active', '负责财务核算、资金管理与财务审批', now()),
        (gen_random_uuid(), v_tid, 'accountant', '会计', 90, 'active', '负责日常账务处理与回款核销', now()),
        (gen_random_uuid(), v_tid, 'hr_specialist', '人事专员', 100, 'active', '负责招聘、培训与员工关系管理', now()),
        (gen_random_uuid(), v_tid, 'admin_staff', '行政专员', 110, 'active', '负责行政后勤与办公资产管理', now()),
        (gen_random_uuid(), v_tid, 'tech_director', '技术总监', 120, 'active', '负责技术架构与研发团队管理', now()),
        (gen_random_uuid(), v_tid, 'engineer', '研发工程师', 130, 'active', '负责产品研发与系统维护', now()),
        (gen_random_uuid(), v_tid, 'tester', '测试工程师', 140, 'active', '负责产品质量保障与测试验收', now());

    INSERT INTO sys.sys_user_post (user_id, post_id)
    SELECT x.user_id, p.id FROM (VALUES
        (u_zhangwei, 'sales_director'), (u_wangfang, 'sales_manager'), (u_lijing, 'sales_manager'),
        (u_liuyang, 'sales_manager'), (u_chenjie, 'sales_rep'), (u_zhaomin, 'sales_rep'),
        (u_huanglei, 'sales_rep'), (u_zhouqiang, 'marketing_specialist'), (u_luohui, 'marketing_specialist'),
        (u_wuting, 'service_manager'), (u_xusong, 'service_rep'), (u_sunli, 'finance_manager'),
        (u_maqiang, 'accountant'), (u_zhudan, 'hr_specialist'), (u_huyan, 'admin_staff'),
        (u_linhao, 'tech_director'), (u_guoyu, 'engineer'), (u_shenmeng, 'engineer'), (u_hejuan, 'tester')
    ) AS x(user_id, post_code)
    JOIN sys.sys_post p ON p.tenant_id = v_tid AND p.code = x.post_code AND p.deleted_at IS NULL;

    -- ================= 5. 角色与授权 =================
    INSERT INTO sys.sys_role (id, tenant_id, code, name, description, data_scope, is_system, created_at, created_by)
    VALUES (gen_random_uuid(), v_tid, 'sales_director', '销售总监', '统筹全国销售业务，可查看全部客户与销售数据', 'all', false, now(), v_admin)
    RETURNING id INTO r_director;
    INSERT INTO sys.sys_role (id, tenant_id, code, name, description, data_scope, is_system, created_at, created_by)
    VALUES (gen_random_uuid(), v_tid, 'sales_manager', '销售经理', '负责所辖大区客户与销售团队管理', 'dept_and_child', false, now(), v_admin)
    RETURNING id INTO r_sales_mgr;
    INSERT INTO sys.sys_role (id, tenant_id, code, name, description, data_scope, is_system, created_at, created_by)
    VALUES (gen_random_uuid(), v_tid, 'sales_rep', '销售专员', '负责本人名下客户、商机与合同跟进', 'self', false, now(), v_admin)
    RETURNING id INTO r_sales_rep;
    INSERT INTO sys.sys_role (id, tenant_id, code, name, description, data_scope, is_system, created_at, created_by)
    VALUES (gen_random_uuid(), v_tid, 'finance_manager', '财务经理', '负责合同回款、财务核算与审计查询', 'all', false, now(), v_admin)
    RETURNING id INTO r_fin_mgr;
    INSERT INTO sys.sys_role (id, tenant_id, code, name, description, data_scope, is_system, created_at, created_by)
    VALUES (gen_random_uuid(), v_tid, 'finance_staff', '财务专员', '负责日常回款登记与核销', 'dept', false, now(), v_admin)
    RETURNING id INTO r_fin_staff;
    INSERT INTO sys.sys_role (id, tenant_id, code, name, description, data_scope, is_system, created_at, created_by)
    VALUES (gen_random_uuid(), v_tid, 'service_manager', '客服主管', '负责客户资料维护与客服团队管理', 'dept_and_child', false, now(), v_admin)
    RETURNING id INTO r_svc_mgr;
    INSERT INTO sys.sys_role (id, tenant_id, code, name, description, data_scope, is_system, created_at, created_by)
    VALUES (gen_random_uuid(), v_tid, 'service_staff', '客服专员', '负责客户与联系人资料维护', 'self', false, now(), v_admin)
    RETURNING id INTO r_svc_staff;
    INSERT INTO sys.sys_role (id, tenant_id, code, name, description, data_scope, is_system, created_at, created_by)
    VALUES (gen_random_uuid(), v_tid, 'marketing_staff', '市场专员', '负责市场线索录入与公海客户维护', 'self', false, now(), v_admin)
    RETURNING id INTO r_mkt;
    INSERT INTO sys.sys_role (id, tenant_id, code, name, description, data_scope, is_system, created_at, created_by)
    VALUES (gen_random_uuid(), v_tid, 'hr_admin', '人事行政专员', '负责用户、部门、岗位与公告管理', 'self', false, now(), v_admin)
    RETURNING id INTO r_hr;
    INSERT INTO sys.sys_role (id, tenant_id, code, name, description, data_scope, is_system, created_at, created_by)
    VALUES (gen_random_uuid(), v_tid, 'viewer', '只读访客', '仅可查看被授权的只读数据', 'self', false, now(), v_admin)
    RETURNING id INTO r_viewer;

    INSERT INTO sys.sys_role_permission (role_id, permission_id, created_at)
    SELECT r_director, p.id, now() FROM sys.sys_permission p WHERE p.code = ANY(ARRAY[
        'crm:customer:list','crm:customer:get','crm:customer:add','crm:customer:edit','crm:customer:delete',
        'crm:customer:export','crm:customer:import','crm:customer:view_sensitive',
        'crm:contact:list','crm:contact:add','crm:contact:edit','crm:contact:delete',
        'crm:opportunity:list','crm:opportunity:add','crm:opportunity:edit','crm:opportunity:delete',
        'crm:contract:list','crm:contract:add','crm:contract:edit','crm:contract:delete',
        'crm:payment:list','crm:payment:add','crm:payment:edit','crm:payment:delete',
        'workflow:request:list','workflow:request:get','workflow:request:add','workflow:request:approve',
        'system:export:list','demo:item:list']);

    INSERT INTO sys.sys_role_permission (role_id, permission_id, created_at)
    SELECT r_sales_mgr, p.id, now() FROM sys.sys_permission p WHERE p.code = ANY(ARRAY[
        'crm:customer:list','crm:customer:get','crm:customer:add','crm:customer:edit',
        'crm:customer:export','crm:customer:import','crm:customer:view_sensitive',
        'crm:contact:list','crm:contact:add','crm:contact:edit','crm:contact:delete',
        'crm:opportunity:list','crm:opportunity:add','crm:opportunity:edit','crm:opportunity:delete',
        'crm:contract:list','crm:contract:add','crm:contract:edit',
        'crm:payment:list','crm:payment:add','crm:payment:edit',
        'workflow:request:list','workflow:request:get','workflow:request:add','workflow:request:approve',
        'system:export:list']);

    INSERT INTO sys.sys_role_permission (role_id, permission_id, created_at)
    SELECT r_sales_rep, p.id, now() FROM sys.sys_permission p WHERE p.code = ANY(ARRAY[
        'crm:customer:list','crm:customer:get','crm:customer:add','crm:customer:edit',
        'crm:contact:list','crm:contact:add','crm:contact:edit',
        'crm:opportunity:list','crm:opportunity:add','crm:opportunity:edit',
        'crm:contract:list','crm:payment:list',
        'workflow:request:list','workflow:request:get','workflow:request:add']);

    INSERT INTO sys.sys_role_permission (role_id, permission_id, created_at)
    SELECT r_fin_mgr, p.id, now() FROM sys.sys_permission p WHERE p.code = ANY(ARRAY[
        'crm:customer:list','crm:customer:get','crm:customer:view_sensitive','crm:contact:list',
        'crm:contract:list','crm:contract:edit',
        'crm:payment:list','crm:payment:add','crm:payment:edit','crm:payment:delete',
        'workflow:request:list','workflow:request:get','workflow:request:add','workflow:request:approve',
        'system:audit:list','system:export:list','system:notice:list','system:file:list']);

    INSERT INTO sys.sys_role_permission (role_id, permission_id, created_at)
    SELECT r_fin_staff, p.id, now() FROM sys.sys_permission p WHERE p.code = ANY(ARRAY[
        'crm:customer:list','crm:customer:get','crm:contract:list',
        'crm:payment:list','crm:payment:add','crm:payment:edit',
        'workflow:request:list','workflow:request:get','workflow:request:add','system:export:list']);

    INSERT INTO sys.sys_role_permission (role_id, permission_id, created_at)
    SELECT r_svc_mgr, p.id, now() FROM sys.sys_permission p WHERE p.code = ANY(ARRAY[
        'crm:customer:list','crm:customer:get','crm:customer:edit','crm:customer:view_sensitive',
        'crm:contact:list','crm:contact:add','crm:contact:edit','crm:contact:delete',
        'workflow:request:list','workflow:request:get','workflow:request:add','system:notice:list']);

    INSERT INTO sys.sys_role_permission (role_id, permission_id, created_at)
    SELECT r_svc_staff, p.id, now() FROM sys.sys_permission p WHERE p.code = ANY(ARRAY[
        'crm:customer:list','crm:customer:get','crm:customer:view_sensitive',
        'crm:contact:list','crm:contact:add','crm:contact:edit','system:notice:list']);

    INSERT INTO sys.sys_role_permission (role_id, permission_id, created_at)
    SELECT r_mkt, p.id, now() FROM sys.sys_permission p WHERE p.code = ANY(ARRAY[
        'crm:customer:list','crm:customer:get','crm:customer:add','crm:customer:edit',
        'crm:contact:list','crm:contact:add','crm:opportunity:list','crm:opportunity:get',
        'crm:opportunity:add','crm:opportunity:edit',
        'workflow:request:list','workflow:request:get','workflow:request:add','system:notice:list']);

    INSERT INTO sys.sys_role_permission (role_id, permission_id, created_at)
    SELECT r_hr, p.id, now() FROM sys.sys_permission p WHERE p.code = ANY(ARRAY[
        'system:user:list','system:user:add','system:user:edit','system:role:list',
        'system:dept:add','system:dept:edit','system:post:list','system:post:add','system:post:edit','system:post:delete',
        'system:notice:list','system:notice:add','system:dict:list','system:file:list','system:config:list']);

    INSERT INTO sys.sys_role_permission (role_id, permission_id, created_at)
    SELECT r_viewer, p.id, now() FROM sys.sys_permission p WHERE p.code = ANY(ARRAY[
        'crm:customer:list','crm:customer:get','crm:contact:list','crm:opportunity:list',
        'crm:contract:list','crm:payment:list','workflow:request:list','workflow:request:get',
        'system:notice:list','system:file:list','system:dict:list','demo:item:list']);

    INSERT INTO sys.sys_user_role (user_id, role_id, created_at)
    SELECT x.u, x.r, now() FROM (VALUES
        (u_zhangwei, r_director),
        (u_wangfang, r_sales_mgr), (u_lijing, r_sales_mgr), (u_liuyang, r_sales_mgr),
        (u_chenjie, r_sales_rep), (u_zhaomin, r_sales_rep), (u_huanglei, r_sales_rep), (u_hanbing, r_sales_rep),
        (u_zhouqiang, r_mkt), (u_luohui, r_mkt),
        (u_wuting, r_svc_mgr), (u_xusong, r_svc_staff),
        (u_sunli, r_fin_mgr), (u_maqiang, r_fin_staff),
        (u_zhudan, r_hr), (u_huyan, r_hr),
        (u_linhao, r_viewer), (u_guoyu, r_viewer), (u_shenmeng, r_viewer), (u_hejuan, r_viewer)
    ) AS x(u, r);

    -- ================= 6. 公告 =================
    INSERT INTO sys.sys_notice (id, tenant_id, title, content, level, status, publisher_id, published_at, created_at)
    VALUES
        (gen_random_uuid(), v_tid, '关于 2026 年元旦放假安排的通知',
         '各部门同事：\n根据国家法定节假日安排，2026 年 1 月 1 日（周四）放假，共 1 天。请各部门提前做好工作交接，妥善安排值班人员，离岗前关闭电源与门窗。\n祝大家新年快乐！',
         'info', 'published', v_admin, now() - interval '6 days', now() - interval '6 days'),
        (gen_random_uuid(), v_tid, 'CRM 客户管理系统新版本上线公告',
         '新版 CRM 已上线，新增客户公海池、商机阶段历史与合同回款联动功能。请大家登录后及时熟悉新功能，使用中如遇到问题请联系客服部。',
         'success', 'published', v_admin, now() - interval '12 days', now() - interval '12 days'),
        (gen_random_uuid(), v_tid, '关于开展年度信息安全培训的通知',
         '为提升全员信息安全意识，公司将于本周五下午 14:00 在三楼会议室开展年度信息安全培训，请全体员工准时参加，培训后进行随堂测试。',
         'info', 'published', v_admin, now() - interval '20 days', now() - interval '20 days'),
        (gen_random_uuid(), v_tid, '关于规范差旅报销流程的通知',
         '即日起，员工差旅报销统一通过线上流程提交，须在出差结束后 7 个工作日内上传发票及行程单。逾期未提交的，财务部将不予受理，请相互转告。',
         'warning', 'published', v_admin, now() - interval '30 days', now() - interval '30 days'),
        (gen_random_uuid(), v_tid, '2026 年度优秀销售团队表彰公示',
         '经公司管理层评审，华北销售大区荣获本年度优秀销售团队称号，陈杰、赵敏等同志获评销售标兵。特此公示，以资鼓励。',
         'success', 'published', v_admin, now() - interval '3 days', now() - interval '3 days'),
        (gen_random_uuid(), v_tid, '系统维护窗口通知（草稿）',
         '计划于本周日 22:00 至次日 02:00 进行数据库例行维护，期间系统将暂停服务。具体时间确认后将另行发布正式通知。',
         'warning', 'draft', v_admin, now() - interval '1 day', now() - interval '1 day');

    -- ================= 7. 参数配置 =================
    INSERT INTO sys.sys_config (id, tenant_id, key, value, name, remark, is_public, created_at)
    VALUES
        (gen_random_uuid(), v_tid, 'site.subtitle', '企业级一体化管理平台', '站点副标题', '登录页与浏览器标题使用', true, now()),
        (gen_random_uuid(), v_tid, 'site.copyright', '© 2026 卓才智能科技有限公司 版权所有', '版权信息', '页面底部版权文案', true, now()),
        (gen_random_uuid(), v_tid, 'support.hotline', '400-800-1234', '客服热线', '对外展示的服务电话', true, now());

    -- ================= 8. 演示插件条目（demo 插件未启用时跳过） =================
    IF to_regclass('demo.demo_item') IS NOT NULL THEN
        INSERT INTO demo.demo_item (id, tenant_id, name, note, created_at, created_by)
        VALUES
            (gen_random_uuid(), v_tid, '客户回访记录模板', '用于记录客户回访情况的标准模板', now() - interval '15 days', v_admin),
            (gen_random_uuid(), v_tid, '合同评审检查清单', '合同签署前需要逐项核对的检查清单', now() - interval '12 days', v_admin),
            (gen_random_uuid(), v_tid, '周例会会议纪要模板', '各部门周例会纪要统一格式', now() - interval '9 days', v_admin),
            (gen_random_uuid(), v_tid, '新员工入职引导清单', '新员工入职首周任务与资料清单', now() - interval '6 days', v_admin),
            (gen_random_uuid(), v_tid, '产品演示环境说明', '演示环境账号与初始化数据说明', now() - interval '2 days', v_admin);
    END IF;

    -- ================= 9. CRM 客户 =================
    INSERT INTO crm.customer
        (id, tenant_id, code, name, level, status, owner_id, dept_id, phone, email, remark, source, industry, is_public, created_at, created_by)
    VALUES
        (gen_random_uuid(), v_tid, 'KH-2026001', '北京华辰精密机械有限公司', 'strategic', 'signed', u_chenjie, d_north, '13810240001', 'huachen@huachen-machinery.cn', '重点战略客户，已完成首批产线数字化改造', 'partner', 'manufacturing', false, now() - interval '180 days', u_chenjie),
        (gen_random_uuid(), v_tid, 'KH-2026002', '上海云帆信息技术有限公司', 'strategic', 'signed', u_wangfang, d_north, '13810240002', 'yunfan@yunfan-tech.cn', '年度框架协议客户，续约意向明确', 'website', 'it', false, now() - interval '150 days', u_wangfang),
        (gen_random_uuid(), v_tid, 'KH-2026003', '深圳前海鼎盛金融服务有限公司', 'important', 'following', u_zhaomin, d_east, '13810240003', 'dingsheng@qianhai-ds.cn', '正在推进风控平台采购立项', 'referral', 'finance', false, now() - interval '120 days', u_zhaomin),
        (gen_random_uuid(), v_tid, 'KH-2026004', '杭州知远教育科技有限公司', 'normal', 'potential', u_lijing, d_east, '13810240004', 'zhiyuan@zhiyuan-edu.cn', '展会获取线索，待回访确认需求', 'expo', 'education', false, now() - interval '20 days', u_lijing),
        (gen_random_uuid(), v_tid, 'KH-2026005', '广州康泰医疗器械有限公司', 'important', 'signed', u_zhaomin, d_east, '13810240005', 'kangtai@kangtai-med.cn', '设备管理系统二期已签约', 'partner', 'healthcare', false, now() - interval '140 days', u_zhaomin),
        (gen_random_uuid(), v_tid, 'KH-2026006', '苏州恒通供应链管理有限公司', 'important', 'following', u_huanglei, d_south, '13810240006', 'hengtong@hengtong-scm.cn', '电话咨询后进入方案评估阶段', 'phone', 'retail', false, now() - interval '95 days', u_huanglei),
        (gen_random_uuid(), v_tid, 'KH-2026007', '南京星辰智能制造有限公司', 'important', 'signed', u_chenjie, d_north, '13810240007', 'xingchen@xingchen-im.cn', '智能工厂项目已上线验收', 'expo', 'manufacturing', false, now() - interval '170 days', u_chenjie),
        (gen_random_uuid(), v_tid, 'KH-2026008', '成都锦江餐饮管理有限公司', 'normal', 'potential', u_lijing, d_east, '13810240008', 'jinjiang@jj-catering.cn', '官网留资，待安排产品演示', 'website', 'retail', false, now() - interval '12 days', u_lijing),
        (gen_random_uuid(), v_tid, 'KH-2026009', '武汉长江航运物流有限公司', 'normal', 'following', u_zhaomin, d_east, '13810240009', 'cjhy@cjshipping.cn', '关注运输调度系统，预算审批中', 'phone', 'other', false, now() - interval '60 days', u_zhaomin),
        (gen_random_uuid(), v_tid, 'KH-2026010', '西安博瑞新材料有限公司', 'important', 'following', u_chenjie, d_north, '13810240010', 'borui@borui-material.cn', '新材料产线升级项目需求调研', 'expo', 'manufacturing', false, now() - interval '75 days', u_chenjie),
        (gen_random_uuid(), v_tid, 'KH-2026011', '天津海河国际贸易有限公司', 'normal', 'lost', u_liuyang, d_south, '13810240011', 'haihe@haihe-trade.cn', '客户预算不足，暂缓合作', 'website', 'retail', false, now() - interval '210 days', u_liuyang),
        (gen_random_uuid(), v_tid, 'KH-2026012', '青岛蓝海海洋科技有限公司', 'normal', 'potential', u_huanglei, d_south, '13810240012', 'lanhai@lanhai-marine.cn', '渠道伙伴推荐，首次接触', 'partner', 'other', false, now() - interval '8 days', u_huanglei),
        (gen_random_uuid(), v_tid, 'KH-2026013', '厦门鹭岛电子商务有限公司', 'important', 'signed', u_zhaomin, d_east, '13810240013', 'ludao@ludao-ecom.cn', '电商中台项目已签约', 'website', 'retail', false, now() - interval '110 days', u_zhaomin),
        (gen_random_uuid(), v_tid, 'KH-2026014', '重庆山城网络科技有限公司', 'normal', 'following', u_liuyang, d_south, '13810240014', 'shancheng@sc-net.cn', '转介绍客户，方案沟通中', 'referral', 'it', false, now() - interval '45 days', u_liuyang),
        (gen_random_uuid(), v_tid, 'KH-2026015', '长沙芙蓉教育咨询有限公司', 'normal', 'potential', u_huanglei, d_south, '13810240015', 'furong@furong-edu.cn', '等待秋季招生项目立项', 'referral', 'education', false, now() - interval '30 days', u_huanglei),
        (gen_random_uuid(), v_tid, 'KH-2026016', '郑州中原汽车零部件有限公司', 'strategic', 'signed', u_chenjie, d_north, '13810240016', 'zhongyuan@zy-auto.cn', '战略合作客户，多个项目并行', 'partner', 'manufacturing', false, now() - interval '200 days', u_chenjie),
        (gen_random_uuid(), v_tid, 'KH-2026017', '合肥科大国创电子有限公司', 'important', 'following', u_wangfang, d_north, '13810240017', 'guochuang@kd-gc.cn', '正在进行技术选型对比', 'expo', 'it', false, now() - interval '55 days', u_wangfang),
        (gen_random_uuid(), v_tid, 'KH-2026018', '济南泉城医药有限公司', 'normal', 'following', u_huanglei, d_south, '13810240018', 'quancheng@qc-pharm.cn', '关注医药仓储管理系统', 'phone', 'healthcare', false, now() - interval '65 days', u_huanglei),
        (gen_random_uuid(), v_tid, 'KH-2026019', '福州闽都保险经纪有限公司', 'normal', 'potential', u_zhaomin, d_east, '13810240019', 'mindu@mindu-ins.cn', '官网咨询，待电话回访', 'website', 'finance', false, now() - interval '15 days', u_zhaomin),
        (gen_random_uuid(), v_tid, 'KH-2026020', '沈阳北方重工设备有限公司', 'normal', 'lost', u_chenjie, d_north, '13810240020', 'beifang@bf-heavy.cn', '项目延期，暂未成交', 'phone', 'manufacturing', false, now() - interval '240 days', u_chenjie),
        (gen_random_uuid(), v_tid, 'KH-2026021', '大连海韵旅游文化有限公司', 'normal', 'potential', u_liuyang, d_south, '13810240021', 'haiyun@dl-haiyun.cn', '初步接触，了解票务系统', 'website', 'other', false, now() - interval '5 days', u_liuyang),
        (gen_random_uuid(), v_tid, 'KH-2026022', '昆明七彩园林绿化有限公司', 'normal', 'potential', u_huanglei, d_south, '13810240022', 'qicai@km-qicai.cn', '转介绍线索，待跟进', 'referral', 'other', false, now() - interval '18 days', u_huanglei),
        (gen_random_uuid(), v_tid, 'KH-2026023', '宁波甬江智能家居有限公司', 'important', 'signed', u_lijing, d_east, '13810240023', 'yongjiang@yj-smart.cn', '智能家居解决方案已签约', 'expo', 'manufacturing', false, now() - interval '100 days', u_lijing),
        (gen_random_uuid(), v_tid, 'KH-2026024', '无锡太湖新能源有限公司', 'important', 'following', u_zhangwei, d_sales, '13810240024', 'taihu@th-energy.cn', '新能源产线数字化项目跟进中', 'partner', 'manufacturing', false, now() - interval '85 days', u_zhangwei),
        (gen_random_uuid(), v_tid, 'KH-2026025', '石家庄冀通建材有限公司', 'normal', 'potential', u_zhangwei, d_sales, '13810240025', 'jitong@jt-building.cn', '公海客户，待分配跟进', 'phone', 'manufacturing', true, now() - interval '40 days', u_zhangwei),
        (gen_random_uuid(), v_tid, 'KH-2026026', '太原晋能煤炭销售有限公司', 'normal', 'following', u_zhangwei, d_sales, '13810240026', 'jinneng@jn-coal.cn', '公海客户，曾有初步接触', 'referral', 'other', true, now() - interval '25 days', u_zhangwei),
        (gen_random_uuid(), v_tid, 'KH-2026027', '贵阳黔灵数据服务有限公司', 'normal', 'potential', u_zhangwei, d_sales, '13810240027', 'qianling@ql-data.cn', '公海客户，官网咨询线索', 'website', 'it', true, now() - interval '3 days', u_zhangwei);

    -- ================= 10. CRM 联系人 =================
    INSERT INTO crm.contact
        (id, tenant_id, customer_id, name, phone, email, is_primary, owner_id, dept_id, created_at, created_by)
    SELECT gen_random_uuid(), v_tid, c.id, x.contact_name, x.phone, x.email, x.is_primary,
           c.owner_id, c.dept_id, c.created_at + interval '2 days', c.created_by
    FROM (VALUES
        ('KH-2026001', '王建国', '13910000001', 'wangjianguo@huachen-machinery.cn', true),
        ('KH-2026001', '刘晓梅', '13910000002', 'liuxiaomei@huachen-machinery.cn', false),
        ('KH-2026002', '陈志强', '13910000003', 'chenzhiqiang@yunfan-tech.cn', true),
        ('KH-2026002', '周晓燕', '13910000004', 'zhouxiaoyan@yunfan-tech.cn', false),
        ('KH-2026003', '林国栋', '13910000005', 'linguodong@qianhai-ds.cn', true),
        ('KH-2026004', '张丽华', '13910000006', 'zhanglihua@zhiyuan-edu.cn', true),
        ('KH-2026005', '李海涛', '13910000007', 'lihaitao@kangtai-med.cn', true),
        ('KH-2026005', '王秀英', '13910000008', 'wangxiuying@kangtai-med.cn', false),
        ('KH-2026006', '陈国强', '13910000009', 'chenguoqiang@hengtong-scm.cn', true),
        ('KH-2026007', '赵志刚', '13910000010', 'zhaozhigang@xingchen-im.cn', true),
        ('KH-2026007', '孙丽娟', '13910000011', 'sunlijuan@xingchen-im.cn', false),
        ('KH-2026008', '刘德明', '13910000012', 'liudeming@jj-catering.cn', true),
        ('KH-2026009', '熊建华', '13910000013', 'xiongjianhua@cjshipping.cn', true),
        ('KH-2026010', '马文博', '13910000014', 'mawenbo@borui-material.cn', true),
        ('KH-2026011', '高志远', '13910000015', 'gaozhiyuan@haihe-trade.cn', true),
        ('KH-2026012', '于海涛', '13910000016', 'yuhaitao@lanhai-marine.cn', true),
        ('KH-2026013', '苏文静', '13910000017', 'suwenjing@ludao-ecom.cn', true),
        ('KH-2026014', '何小军', '13910000018', 'hexiaojun@sc-net.cn', true),
        ('KH-2026015', '彭丽君', '13910000019', 'penglijun@furong-edu.cn', true),
        ('KH-2026016', '郭建军', '13910000020', 'guojianjun@zy-auto.cn', true),
        ('KH-2026016', '徐丽娜', '13910000021', 'xulina@zy-auto.cn', false),
        ('KH-2026017', '吴海峰', '13910000022', 'wuhaifeng@kd-gc.cn', true),
        ('KH-2026018', '张振华', '13910000023', 'zhangzhenhua@qc-pharm.cn', true),
        ('KH-2026019', '郑晓明', '13910000024', 'zhengxiaoming@mindu-ins.cn', true),
        ('KH-2026020', '王铁柱', '13910000025', 'wangtiezhu@bf-heavy.cn', true),
        ('KH-2026021', '林海涛', '13910000026', 'linhaitao@dl-haiyun.cn', true),
        ('KH-2026022', '段云霞', '13910000027', 'duanyunxia@km-qicai.cn', true),
        ('KH-2026023', '周立新', '13910000028', 'zhoulixin@yj-smart.cn', true),
        ('KH-2026024', '钱国华', '13910000029', 'qianguohua@th-energy.cn', true),
        ('KH-2026025', '韩建国', '13910000030', 'hanjianguo@jt-building.cn', true),
        ('KH-2026026', '田志强', '13910000031', 'tianzhiqiang@jn-coal.cn', true),
        ('KH-2026027', '杨晓东', '13910000032', 'yangxiaodong@ql-data.cn', true)
    ) AS x(cust_code, contact_name, phone, email, is_primary)
    JOIN crm.customer c ON c.tenant_id = v_tid AND c.code = x.cust_code AND c.deleted_at IS NULL;

    -- ================= 11. CRM 商机 =================
    INSERT INTO crm.opportunity
        (id, tenant_id, customer_id, name, amount_cents, stage, expected_close, owner_id, dept_id, created_at, created_by)
    SELECT gen_random_uuid(), v_tid, c.id, x.opp_name, x.amount_cents, x.stage,
           now() + (x.close_days || ' days')::interval, o.id, o.dept_id,
           now() - (x.created_days || ' days')::interval, o.id
    FROM (VALUES
        ('KH-2026001', '华辰精密产线数字化改造项目', 128000000, 'won', -30, 180, 'chenjie'),
        ('KH-2026001', '华辰精密二期扩产系统项目', 68000000, 'negotiation', 45, 60, 'chenjie'),
        ('KH-2026002', '云帆信息数据中台一期', 96000000, 'won', -20, 150, 'wangfang'),
        ('KH-2026003', '前海鼎盛风控平台采购项目', 52000000, 'proposal', 30, 90, 'zhaomin'),
        ('KH-2026004', '知远教育智慧校园项目', 18500000, 'initial', 75, 15, 'lijing'),
        ('KH-2026005', '康泰医疗设备管理系统二期', 43000000, 'won', -10, 140, 'zhaomin'),
        ('KH-2026006', '恒通供应链仓储调度系统', 31000000, 'negotiation', 20, 80, 'huanglei'),
        ('KH-2026007', '星辰智能工厂 MES 项目', 120000000, 'won', -45, 170, 'chenjie'),
        ('KH-2026008', '锦江餐饮门店收银升级项目', 9800000, 'initial', 60, 10, 'lijing'),
        ('KH-2026009', '长江航运运输调度平台', 26000000, 'proposal', 40, 50, 'zhaomin'),
        ('KH-2026010', '博瑞新材料产线升级项目', 58000000, 'negotiation', 25, 65, 'chenjie'),
        ('KH-2026012', '蓝海海洋设备巡检系统', 12000000, 'initial', 80, 6, 'huanglei'),
        ('KH-2026013', '鹭岛电商中台项目', 88000000, 'won', -25, 110, 'zhaomin'),
        ('KH-2026014', '山城网络客户数据平台', 21000000, 'proposal', 35, 35, 'liuyang'),
        ('KH-2026016', '中原汽车零部件数字化工厂', 150000000, 'won', -60, 200, 'chenjie'),
        ('KH-2026016', '中原汽车二期供应链协同项目', 75000000, 'proposal', 50, 50, 'chenjie'),
        ('KH-2026017', '科大国创技术选型项目', 34000000, 'negotiation', 15, 45, 'wangfang'),
        ('KH-2026018', '泉城医药智慧仓储项目', 29000000, 'proposal', 28, 55, 'huanglei'),
        ('KH-2026023', '甬江智能家居智能制造项目', 47000000, 'won', -15, 100, 'lijing'),
        ('KH-2026024', '太湖新能源数字化产线项目', 65000000, 'negotiation', 45, 85, 'zhangwei'),
        ('KH-2026020', '北方重工产线改造项目', 40000000, 'lost', -20, 220, 'chenjie'),
        ('KH-2026019', '闽都保险数据平台项目', 17000000, 'lost', -35, 100, 'zhaomin')
    ) AS x(cust_code, opp_name, amount_cents, stage, close_days, created_days, owner_username)
    JOIN crm.customer c ON c.tenant_id = v_tid AND c.code = x.cust_code AND c.deleted_at IS NULL
    JOIN sys.sys_user o ON o.tenant_id = v_tid AND o.username = x.owner_username AND o.deleted_at IS NULL;

    -- ================= 12. CRM 合同 =================
    INSERT INTO crm.contract
        (id, tenant_id, customer_id, contract_no, name, amount_cents, status, signed_at,
         owner_id, dept_id, opportunity_id, created_at, created_by)
    SELECT gen_random_uuid(), v_tid, c.id, x.contract_no, x.name, x.amount_cents, x.status,
           CASE WHEN x.signed_days IS NULL THEN NULL ELSE now() - (x.signed_days || ' days')::interval END,
           o.id, o.dept_id, op.id,
           now() - ((COALESCE(x.signed_days, 10) + 2) || ' days')::interval, o.id
    FROM (VALUES
        ('HT-2026-0001', '华辰精密产线数字化改造合同', 'KH-2026001', 128000000, 'completed', 85, 'chenjie', '华辰精密产线数字化改造项目'),
        ('HT-2026-0002', '云帆信息数据中台一期合同', 'KH-2026002', 96000000, 'completed', 55, 'wangfang', '云帆信息数据中台一期'),
        ('HT-2026-0003', '康泰医疗设备管理系统二期合同', 'KH-2026005', 43000000, 'active', 45, 'zhaomin', '康泰医疗设备管理系统二期'),
        ('HT-2026-0004', '星辰智能工厂 MES 项目合同', 'KH-2026007', 120000000, 'completed', 115, 'chenjie', '星辰智能工厂 MES 项目'),
        ('HT-2026-0005', '鹭岛电商中台项目合同', 'KH-2026013', 88000000, 'active', 65, 'zhaomin', '鹭岛电商中台项目'),
        ('HT-2026-0006', '中原汽车零部件数字化工厂合同', 'KH-2026016', 150000000, 'active', 125, 'chenjie', '中原汽车零部件数字化工厂'),
        ('HT-2026-0007', '甬江智能家居智能制造项目合同', 'KH-2026023', 47000000, 'active', 50, 'lijing', '甬江智能家居智能制造项目'),
        ('HT-2026-0008', '恒通供应链仓储调度系统合同', 'KH-2026006', 31000000, 'draft', NULL, 'huanglei', NULL),
        ('HT-2026-0009', '前海鼎盛风控平台采购合同', 'KH-2026003', 52000000, 'draft', NULL, 'zhaomin', NULL),
        ('HT-2026-0010', '知远教育智慧校园服务合同', 'KH-2026004', 18500000, 'draft', NULL, 'lijing', NULL),
        ('HT-2026-0011', '博瑞新材料产线升级补充协议', 'KH-2026010', 15000000, 'active', 30, 'chenjie', NULL),
        ('HT-2026-0012', '蓝海海洋设备巡检系统合同', 'KH-2026012', 12000000, 'void', NULL, 'huanglei', NULL),
        ('HT-2026-0013', '泉城医药智慧仓储系统合同', 'KH-2026018', 29000000, 'active', 38, 'huanglei', NULL),
        ('HT-2026-0014', '太湖新能源数字化产线一期合同', 'KH-2026024', 65000000, 'active', 20, 'zhangwei', '太湖新能源数字化产线项目')
    ) AS x(contract_no, name, cust_code, amount_cents, status, signed_days, owner_username, opp_name)
    JOIN crm.customer c ON c.tenant_id = v_tid AND c.code = x.cust_code AND c.deleted_at IS NULL
    JOIN sys.sys_user o ON o.tenant_id = v_tid AND o.username = x.owner_username AND o.deleted_at IS NULL
    LEFT JOIN crm.opportunity op ON op.tenant_id = v_tid AND op.name = x.opp_name AND op.deleted_at IS NULL;

    -- ================= 13. CRM 回款 =================
    -- 回款插入会触发合同已回款金额与每日回款汇总的同步更新。
    INSERT INTO crm.payment
        (id, tenant_id, contract_id, payment_no, amount_cents, paid_at, method, owner_id, dept_id, created_at, created_by)
    SELECT gen_random_uuid(), v_tid, ct.id, x.payment_no, x.amount_cents,
           now() - (x.paid_days || ' days')::interval, x.method,
           ct.owner_id, ct.dept_id, now() - (x.paid_days || ' days')::interval, ct.created_by
    FROM (VALUES
        ('HK-2026-0001', 'HT-2026-0001', 38400000, 84, 'transfer'),
        ('HK-2026-0002', 'HT-2026-0001', 51200000, 60, 'transfer'),
        ('HK-2026-0003', 'HT-2026-0001', 38400000, 40, 'online'),
        ('HK-2026-0004', 'HT-2026-0002', 28800000, 54, 'transfer'),
        ('HK-2026-0005', 'HT-2026-0002', 67200000, 35, 'transfer'),
        ('HK-2026-0006', 'HT-2026-0003', 12900000, 44, 'transfer'),
        ('HK-2026-0007', 'HT-2026-0003', 12900000, 25, 'acceptance'),
        ('HK-2026-0008', 'HT-2026-0004', 36000000, 114, 'transfer'),
        ('HK-2026-0009', 'HT-2026-0004', 84000000, 90, 'transfer'),
        ('HK-2026-0010', 'HT-2026-0005', 26400000, 64, 'transfer'),
        ('HK-2026-0011', 'HT-2026-0005', 17600000, 40, 'online'),
        ('HK-2026-0012', 'HT-2026-0006', 45000000, 124, 'transfer'),
        ('HK-2026-0013', 'HT-2026-0006', 15000000, 100, 'acceptance'),
        ('HK-2026-0014', 'HT-2026-0007', 14100000, 49, 'transfer'),
        ('HK-2026-0015', 'HT-2026-0011', 15000000, 29, 'transfer'),
        ('HK-2026-0016', 'HT-2026-0013', 14500000, 37, 'transfer'),
        ('HK-2026-0017', 'HT-2026-0014', 13000000, 19, 'transfer')
    ) AS x(payment_no, contract_no, amount_cents, paid_days, method)
    JOIN crm.contract ct ON ct.tenant_id = v_tid AND ct.contract_no = x.contract_no AND ct.deleted_at IS NULL;

    -- ================= 14. 商机阶段历史（支撑转化率与停留时长分析） =================
    -- 新商机插入时触发器已写入一条从 NULL 到当前阶段的记录；这里重建完整阶段流转轨迹。
    DELETE FROM crm.opportunity_stage_history WHERE tenant_id = v_tid;

    INSERT INTO crm.opportunity_stage_history (id, tenant_id, opportunity_id, from_stage, to_stage, changed_at, changed_by)
    SELECT gen_random_uuid(), c.tenant_id, c.id, NULL, 'initial', c.created_at, c.created_by
    FROM crm.opportunity c
    WHERE c.tenant_id = v_tid AND c.deleted_at IS NULL;

    INSERT INTO crm.opportunity_stage_history (id, tenant_id, opportunity_id, from_stage, to_stage, changed_at, changed_by)
    SELECT gen_random_uuid(), c.tenant_id, c.id, 'initial', 'proposal',
           c.created_at + (now() - c.created_at) * 0.3, c.created_by
    FROM crm.opportunity c
    WHERE c.tenant_id = v_tid AND c.deleted_at IS NULL AND c.stage IN ('proposal', 'negotiation', 'won', 'lost');

    INSERT INTO crm.opportunity_stage_history (id, tenant_id, opportunity_id, from_stage, to_stage, changed_at, changed_by)
    SELECT gen_random_uuid(), c.tenant_id, c.id, 'proposal', 'negotiation',
           c.created_at + (now() - c.created_at) * 0.6, c.created_by
    FROM crm.opportunity c
    WHERE c.tenant_id = v_tid AND c.deleted_at IS NULL AND c.stage IN ('negotiation', 'won');

    INSERT INTO crm.opportunity_stage_history (id, tenant_id, opportunity_id, from_stage, to_stage, changed_at, changed_by)
    SELECT gen_random_uuid(), c.tenant_id, c.id, 'negotiation', 'won',
           c.created_at + (now() - c.created_at) * 0.85, c.created_by
    FROM crm.opportunity c
    WHERE c.tenant_id = v_tid AND c.deleted_at IS NULL AND c.stage = 'won';

    INSERT INTO crm.opportunity_stage_history (id, tenant_id, opportunity_id, from_stage, to_stage, changed_at, changed_by)
    SELECT gen_random_uuid(), c.tenant_id, c.id, 'proposal', 'lost',
           c.created_at + (now() - c.created_at) * 0.7, c.created_by
    FROM crm.opportunity c
    WHERE c.tenant_id = v_tid AND c.deleted_at IS NULL AND c.stage = 'lost';

    -- ================= 15. CRM 跟进记录与下一次联系 =================
    -- 覆盖电话/拜访/邮件/会议/备注/系统事件六种类型：
    --   - pending 且 next_action_days 为负的 3 条已到期，提醒任务会给负责人入队通知；
    --   - completed 的行保留完成时间与完成人；system 行为商机阶段变更业务事件。
    INSERT INTO crm.activity
        (id, tenant_id, customer_id, activity_type, subject, content, occurred_at,
         next_action_at, next_action_status, next_action_completed_at, next_action_completed_by,
         owner_id, dept_id, created_at, created_by)
    SELECT gen_random_uuid(), v_tid, c.id, x.activity_type, x.subject, x.content,
           now() - (x.occurred_days || ' days')::interval,
           CASE WHEN x.next_action_days IS NULL THEN NULL
                ELSE now() + (x.next_action_days || ' days')::interval END,
           COALESCE(x.next_status, 'none'),
           CASE WHEN x.completed_days IS NULL THEN NULL
                ELSE now() - (x.completed_days || ' days')::interval END,
           CASE WHEN x.completed_days IS NULL THEN NULL ELSE c.owner_id END,
           c.owner_id, c.dept_id,
           now() - (x.occurred_days || ' days')::interval, c.owner_id
    FROM (VALUES
        ('KH-2026001', 'phone', '电话确认二期扩产预算', '与王建国确认二期扩产预算已列入 2027 年第一季度计划，需在月底前提交实施方案与报价。', 5, 2, 'pending', NULL),
        ('KH-2026001', 'visit', '现场走访华辰精密产线', '走访一号车间，一期系统运行稳定；客户提出二期需对接 MES 与仓储系统。', 20, -1, 'pending', NULL),
        ('KH-2026001', 'meeting', '二期扩产项目需求评审会', '与客户信息部共同评审需求清单，确认 12 项核心功能范围与验收标准。', 32, -22, 'completed', 21),
        ('KH-2026001', 'system', '商机「华辰精密产线数字化改造项目」阶段变更', '阶段：negotiation → won', 30, NULL, 'none', NULL),
        ('KH-2026002', 'meeting', '年度框架协议续约沟通会', '与陈志强沟通 2027 年度续约范围，客户希望增加数据治理模块。', 12, 5, 'pending', NULL),
        ('KH-2026002', 'email', '发送续约报价单与实施方案', '已通过邮件发送续约报价单与实施排期，等待客户内部审批。', 10, -6, 'completed', 6),
        ('KH-2026002', 'system', '商机「云帆信息数据中台一期」阶段变更', '阶段：negotiation → won', 20, NULL, 'none', NULL),
        ('KH-2026003', 'phone', '风控平台立项进度回访', '林国栋反馈立项材料已提交投委会，预计本月下旬出结论。', 3, -2, 'pending', NULL),
        ('KH-2026004', 'phone', '展会线索首次回访', '张丽华确认学校计划在春季学期启动智慧校园建设，需补充方案与预算说明。', 6, 1, 'pending', NULL),
        ('KH-2026005', 'visit', '设备管理系统二期上线回访', '现场查看二期运行情况，客户满意度较高，提出报表定制需求。', 15, -8, 'completed', 8),
        ('KH-2026005', 'system', '商机「康泰医疗设备管理系统二期」阶段变更', '阶段：proposal → won', 12, NULL, 'none', NULL),
        ('KH-2026006', 'meeting', '仓储调度系统方案评审会', '与陈国强逐项评审调度系统方案，客户重点关心与现有 WMS 的对接方式。', 8, 3, 'pending', NULL),
        ('KH-2026007', 'visit', 'MES 项目上线验收回访', '赵志刚确认 MES 已通过验收，二期需求待客户内部立项。', 25, -15, 'completed', 15),
        ('KH-2026007', 'system', '商机「星辰智能工厂 MES 项目」阶段变更', '阶段：negotiation → won', 45, NULL, 'none', NULL),
        ('KH-2026008', 'phone', '官网留资客户首次电话回访', '刘德明确认关注门店收银升级，计划先在 3 家门店试点。', 1, 2, 'pending', NULL),
        ('KH-2026009', 'phone', '运输调度平台预算审批跟进', '熊建华反馈预算仍在审批，需补充一份投资回报测算说明。', 4, 4, 'pending', NULL),
        ('KH-2026010', 'meeting', '产线升级需求调研会', '与马文博确认项目范围，重点在质量追溯与设备联网两块。', 9, 2, 'pending', NULL),
        ('KH-2026012', 'email', '发送设备巡检系统介绍资料', '已发送巡检系统介绍与同类案例，等待于海涛反馈。', 2, 3, 'pending', NULL),
        ('KH-2026013', 'phone', '电商中台项目双周例会', '苏文静通报项目进度，第二阶段接口联调按计划推进。', 7, 7, 'pending', NULL),
        ('KH-2026014', 'visit', '客户数据平台现场沟通', '何小军希望增加会员标签能力，已记录为方案变更需求。', 11, -4, 'completed', 4),
        ('KH-2026016', 'meeting', '二期供应链协同项目启动会', '郭建军带队参加启动会，确认项目里程碑与双方责任人。', 6, 10, 'pending', NULL),
        ('KH-2026016', 'system', '商机「中原汽车零部件数字化工厂」阶段变更', '阶段：negotiation → won', 60, NULL, 'none', NULL),
        ('KH-2026018', 'phone', '智慧仓储方案答疑', '张振华询问库位优化算法与硬件兼容性，已安排技术同事下周对接。', 5, 6, 'pending', NULL),
        ('KH-2026019', 'note', '客户预算冻结，暂缓跟进', '郑晓明表示本年度预算已冻结，建议 2027 年第一季度再联系。', 10, NULL, 'none', NULL),
        ('KH-2026021', 'phone', '票务系统需求初步沟通', '林海涛介绍了景区票务现状，希望了解线上分销与核销能力。', 4, -1, 'pending', NULL),
        ('KH-2026023', 'visit', '智能制造项目验收回访', '周立新确认项目验收通过，提出后续运维服务需求。', 18, -10, 'completed', 10),
        ('KH-2026023', 'system', '商机「甬江智能家居智能制造项目」阶段变更', '阶段：negotiation → won', 15, NULL, 'none', NULL),
        ('KH-2026024', 'phone', '数字化产线方案交流', '钱国华关注产线数字孪生，已约定下周做方案演示。', 3, 2, 'pending', NULL),
        ('KH-2026027', 'phone', '公海客户官网咨询回访', '杨晓东希望了解数据服务报价，需转给销售同事跟进。', 2, 1, 'pending', NULL)
    ) AS x(cust_code, activity_type, subject, content, occurred_days, next_action_days, next_status, completed_days)
    JOIN crm.customer c ON c.tenant_id = v_tid AND c.code = x.cust_code AND c.deleted_at IS NULL;
END $$;

COMMIT;
