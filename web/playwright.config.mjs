import {defineConfig} from '@playwright/test';
const base=process.env.CELLWEAVE_BASE||'/';
const origin='http://127.0.0.1:4189';
export default defineConfig({
 testDir:'tests',workers:1,use:{baseURL:origin+base,launchOptions:process.env.CHROMIUM_PATH?{executablePath:process.env.CHROMIUM_PATH}:{}},
 webServer:{command:'node serve-test.mjs',url:origin+base,timeout:30000,reuseExistingServer:false}
});
