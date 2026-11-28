import 'veil-tokens/reset.css';
import 'veil-tokens/tokens.css';
import 'veil-tokens/registers.css';
import 'veil-tokens/fonts.css';
import 'veil-tokens/register-fonts.css';
import '@xterm/xterm/css/xterm.css';
import '$core/prose.css';
import { mount } from 'svelte';
import { App } from './shell';

const target = document.querySelector('#app');
if (target === null) throw new Error('index.html has no #app');

export default mount(App, { target });
