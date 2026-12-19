<script setup lang="ts">
import { useBrowser } from "../../stores/browser";
import Icon from "../common/Icon.vue";

const b = useBrowser();
const props = defineProps<{ tabId?: string }>();
</script>

<template>
  <section class="private-page" aria-label="InPrivate">
    <div>
      <Icon name="shield" :size="40" />
      <h1>InPrivate</h1>
      <button @click="b.openCommand('edit', props.tabId)">
        <Icon name="search" :size="17" />
        <span>搜索或输入地址</span>
        <kbd v-if="b.shortcutLabel('address')">{{ b.shortcutLabel('address') }}</kbd>
      </button>
      <p>关闭此窗口后，Rove 会清除本次浏览记录、Cookie 和网站数据。下载的文件会保留在设备上。</p>
      <p>你访问的网站和网络管理员仍可能看到你的活动。</p>
    </div>
  </section>
</template>

<style scoped>
.private-page {
  display: grid;
  height: 100%;
  overflow: auto;
  padding: 24px;
  background: #000;
  color: #f5f5f7;
  text-align: center;
}
.private-page > div { margin: auto; width: min(100%, 440px); }
h1 { margin: 12px 0 28px; font-size: 32px; font-weight: 600; letter-spacing: -1px; }
button {
  display: flex;
  align-items: center;
  width: 100%;
  gap: 12px;
  padding: 14px 18px;
  background: #191919;
  border: 1px solid #383838;
  border-radius: 14px;
  color: #ccc;
  cursor: text;
  margin-bottom: 24px;
}
button:hover, button:focus-visible { border-color: #888; }
kbd { margin-left: auto; font-family: inherit; font-size: 12px; }
p { margin: 8px 0; font-size: 13px; line-height: 1.75; color: #aaa; }
</style>
