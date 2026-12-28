import { defineConfig } from 'astro/config';
export default defineConfig({ site: 'https://intrepion.github.io', base: process.env.CELLWEAVE_BASE || '/' });
