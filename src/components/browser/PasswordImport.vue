<script setup lang="ts">
import { computed } from "vue";
import { useBrowser } from "../../stores/browser";

defineProps<{ settings?: boolean }>();
const b = useBrowser();
const report = computed(() => b.state.onboarding?.imports?.find((r) => r.id === "password-file"));
</script>

<template>
  <div :class="settings ? 'setting-row' : 'import-passwords'">
    <div :class="{ 'setting-description': settings }">
      <strong>{{ b.t("从其他浏览器导入密码") }}</strong>
      <p>{{ b.t("在 Edge 中确认个人资料，打开密码列表旁的“…”菜单，选择“导出密码”。回到 Rove，选择导出的 CSV 文件。") }}</p>
      <div class="password-actions">
        <button type="button" :class="settings ? 'setting-button' : 'import-file-button'"
          :disabled="b.importBusy || !b.native" @click="b.send({ type: 'openEdgePasswords' })">
          {{ b.t("打开 Edge 密码管理器") }}
        </button>
        <button type="button" :class="settings ? 'setting-button' : 'import-file-button'"
          :disabled="b.importBusy || !b.native" @click="b.importPasswords()">
          {{ b.t("导入密码文件…") }}
        </button>
      </div>
      <p>{{ b.t("Rove 使用当前 Windows 账户加密保存密码，已有账号不会被覆盖。CSV 含明文密码，请在确认导入成功后删除文件。") }}</p>
      <div role="status" aria-live="polite">
        <p v-if="settings && b.importBusy">{{ b.t("正在导入，请稍候…") }}</p>
        <template v-else-if="report">
          <p>{{ b.t("上次导入") }} · {{ b.t("已导入 {count} 个密码", { count: report.passwords }) }}<span v-if="report.skipped">{{ b.t("，跳过 {count} 个重复或无效项目", { count: report.skipped }) }}</span></p>
          <p v-for="problem in report.problems" :key="problem" class="import-problem">{{ b.message(problem) }}</p>
        </template>
      </div>
    </div>
  </div>
</template>

<style scoped>
.password-actions { display: flex; flex-wrap: wrap; gap: 8px; margin: 10px 0; }
.password-actions button:disabled { opacity: .55; }
.setting-description .import-problem { color: var(--ink); }
</style>
