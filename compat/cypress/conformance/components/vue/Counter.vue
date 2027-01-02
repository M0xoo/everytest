<script setup>
import { onMounted, onUnmounted, ref } from 'vue';
import './counter.css';

const props = defineProps({ name: { type: String, default: 'counter' }, start: { type: Number, default: 0 } });
const emit = defineEmits(['count']);
const count = ref(props.start);
onMounted(() => window.order.push(`${props.name} is there`));
onUnmounted(() => window.order.push(`${props.name} is gone`));
const add = () => {
  count.value += 1;
  emit('count', count.value);
};
</script>

<template>
  <div class="counter">
    <button class="add" @click="add">add</button>
    <output>{{ count }}</output>
    <label>Name <input :value="name" @input="({ target }) => order(`typed ${target.value}`)"></label>
    <slot />
  </div>
</template>

<script>
const order = (text) => window.order.push(text);
</script>

<style scoped>
.add { width: 120px; height: 30px; }
</style>
