#!/usr/bin/env node
/**
 * Repeatable consent check.
 *
 * Five behaviours, each of which has to hold for the gate to mean anything:
 *   A. before a decision — no container, no cookie, no dataLayer, banner shown;
 *   B. accept — the container loads, the consent default is the first entry,
 *      `_ga` appears, the banner closes;
 *   C. return visit with a grant — loads again without asking;
 *   D. withdrawal — consent moves to denied, the cookies are expired, the
 *      document reloads without the container, and the stored choice is denied;
 *   E. reject — nothing is requested, and the rejection survives a reload.
 *
 * Requests to `google-analytics.com` are aborted at the route level, so the
 * check can run against a real container without sending a single measurement
 * to the live property. What is asserted is the request to googletagmanager.com,
 * which is what "the container was loaded" actually means.
 *
 * Usage:
 *   npm run consent                        # http://localhost:3000
 *   npm run consent -- --base-url https://ultranetwork.cc
 *
 * A server has to be running: like the accessibility scan, this script never
 * starts one. Every route timing out is a missing server, not a consent bug.
 */
import process from "node:process";
import { chromium } from "playwright-core";
import { resolveChrome } from "./browser.mjs";

const CONSENT_KEY = "ultranet.consent.v1";
const GTM_ID = "GTM-PWLB4BJW";
const STORAGE_GRANTED = "granted";
const STORAGE_DENIED = "denied";

/**
 * The container exists but carries no GA4 tag yet, so accepting consent loads
 * GTM and nothing fires: no `_ga`, no collect request. The gate still has to be
 * checked, but the two assertions that only make sense once a measurement tag
 * exists are skipped and reported — never counted as passes.
 *
 * Set to false the moment GTM-PWLB4BJW has its GA4 tag; the skipped lines then
 * run for real.
 */
const ANALYTICS_PAUSED = true;

function parseArgs(argv) {
  const options = { baseUrl: process.env.CONSENT_BASE_URL ?? "http://localhost:3000" };
  for (let i = 0; i < argv.length; i += 1) {
    const [flag, inline] = argv[i].split("=");
    const value = inline ?? argv[i + 1];
    if (flag === "--base-url") {
      options.baseUrl = value.replace(/\/$/, "");
      if (inline === undefined) i += 1;
    }
  }
  return options;
}

const options = parseArgs(process.argv.slice(2));

let failures = 0;
let checks = 0;

let skipped = 0;

function skip(name, why) {
  skipped += 1;
  console.log(`skip ${name}  (${why})`);
}

function check(name, ok, detail) {
  checks += 1;
  if (!ok) failures += 1;
  const suffix = detail ? `  (${detail})` : "";
  console.log(`${ok ? "ok  " : "FAIL"} ${name}${suffix}`);
}

/** Requests whose host is GTM or GA, in the order they were made. */
function analyticsRequests(requests) {
  return requests.filter((url) => /googletagmanager\.com|google-analytics\.com|analytics\.google\.com/.test(url));
}

function containerRequests(requests) {
  return requests.filter((url) => url.includes("googletagmanager.com") && url.includes(`id=${GTM_ID}`));
}

async function newTrackedPage(context, baseUrl) {
  const page = await context.newPage();
  const requests = [];
  page.on("request", (request) => requests.push(request.url()));
  await page.goto(`${baseUrl}/`, { waitUntil: "domcontentloaded", timeout: 45000 });
  await page.waitForTimeout(2500);
  return { page, requests };
}

async function storedChoice(page) {
  return page.evaluate((key) => window.localStorage.getItem(key), CONSENT_KEY);
}

async function cookieNames(context) {
  return (await context.cookies()).map((cookie) => cookie.name);
}

/** No measurement data may leave this machine while the check runs. */
async function blockMeasurement(context) {
  await context.route(/google-analytics\.com|analytics\.google\.com/, (route) => route.abort());
}

/**
 * Case-insensitive contains. `innerText` returns the text *after*
 * `text-transform`, and these labels are styled uppercase, so a literal
 * comparison would fail on a correct page.
 */
const says = (haystack, needle) => haystack.toLowerCase().includes(needle.toLowerCase());

const banner = (page) => page.getByRole("region", { name: "Analytics consent" });
const acceptButton = (page) => page.getByRole("button", { name: "Accept analytics" });
const rejectButton = (page) => page.getByRole("button", { name: "Reject analytics" });
const stripText = async (page) => page.locator('aside[aria-label="Privacy settings"]').innerText();

if (ANALYTICS_PAUSED) {
  console.log(`note analytics is paused: ${GTM_ID} carries no GA4 tag, so the two cookie assertions are skipped`);
}

const browser = await chromium.launch({ executablePath: resolveChrome(), args: ["--no-sandbox"] });

try {
  // ---- A, B, C, D: one visitor from no-decision through withdrawal -------
  console.log("note fresh visitor -> accept -> return visit -> withdraw");
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, reducedMotion: "reduce" });
  await blockMeasurement(context);
  const { page, requests } = await newTrackedPage(context, options.baseUrl);

  // A
  check("no container request before a decision", analyticsRequests(requests).length === 0, `${analyticsRequests(requests).length} requests`);
  check("no _ga cookie before a decision", (await cookieNames(context)).every((name) => !name.startsWith("_ga")));
  check("no dataLayer before a decision", (await page.evaluate(() => typeof window.dataLayer)) === "undefined");
  check("no stored choice before a decision", (await storedChoice(page)) === null);
  check("banner is shown before a decision", await banner(page).isVisible());
  const buttons = await page.getByRole("button", { name: "Accept analytics" }).count();
  check("reject is offered as a button, not as a hidden option", (await rejectButton(page).count()) === buttons, `${buttons} accept vs reject`);
  const acceptBox = await acceptButton(page).boundingBox();
  const rejectBox = await rejectButton(page).boundingBox();
  check("accept and reject are the same size", Boolean(acceptBox && rejectBox) && Math.abs(acceptBox.height - rejectBox.height) <= 1 && Math.abs(acceptBox.width - rejectBox.width) <= 1, acceptBox && rejectBox ? `${Math.round(acceptBox.width)}x${Math.round(acceptBox.height)} vs ${Math.round(rejectBox.width)}x${Math.round(rejectBox.height)}` : "no box");
  const firstFocusable = await page.evaluate(() => {
    const selectors = "a[href], button, input, select, textarea, [tabindex]:not([tabindex='-1'])";
    const first = Array.from(document.querySelectorAll(selectors)).find((element) => {
      const style = window.getComputedStyle(element);
      return style.display !== "none" && style.visibility !== "hidden";
    });
    return first ? first.getAttribute("href") : null;
  });
  check("skip link is still the first focusable element", firstFocusable === "#main-content", String(firstFocusable));

  // B
  await acceptButton(page).click();
  await page.waitForTimeout(5000);
  check("accepting requests the container", containerRequests(requests).length > 0, containerRequests(requests)[0] ?? "none");
  const firstEntry = await page.evaluate(() => (Array.isArray(window.dataLayer) ? window.dataLayer[0] : null));
  check("consent default is the first dataLayer entry", Boolean(firstEntry) && firstEntry[0] === "consent" && firstEntry[1] === "default", `${JSON.stringify(firstEntry?.[0])}/${JSON.stringify(firstEntry?.[1])}`);
  if (ANALYTICS_PAUSED) {
    skip("accepting writes _ga", `container ${GTM_ID} has no GA4 tag yet`);
  } else {
    check("accepting writes _ga", (await cookieNames(context)).some((name) => name.startsWith("_ga")));
  }
  check("accepting is stored", (await storedChoice(page)) === STORAGE_GRANTED);
  check("banner closes after a decision", !(await banner(page).isVisible()));
  check("privacy bar reports analytics on", says(await stripText(page), "analytics: on"));

  // C
  const beforeReload = requests.length;
  await page.reload({ waitUntil: "domcontentloaded", timeout: 45000 });
  await page.waitForTimeout(4000);
  check("a granted visitor loads the container again", containerRequests(requests.slice(beforeReload)).length > 0);
  check("a granted visitor is not asked again", !(await banner(page).isVisible()));

  // D
  await page.getByRole("button", { name: "Change consent" }).click();
  await page.waitForTimeout(800);
  check("the banner reopens on request", await banner(page).isVisible());
  check("the banner states the current choice", says(await banner(page).innerText(), "current: analytics on"));

  const beforeWithdraw = requests.length;
  await rejectButton(page).click();
  await page.waitForTimeout(6000);
  check("withdrawal loads no container on the new document", containerRequests(requests.slice(beforeWithdraw)).length === 0, `${containerRequests(requests.slice(beforeWithdraw)).length} container requests`);
  if (ANALYTICS_PAUSED) {
    skip("withdrawal removes the GA cookies", "no GA4 tag ran, so there was nothing to remove");
  } else {
    check("withdrawal removes the GA cookies", (await cookieNames(context)).every((name) => !name.startsWith("_ga")), (await cookieNames(context)).join(",") || "none");
  }
  check("withdrawal records the denial", (await storedChoice(page)) === STORAGE_DENIED);
  check("withdrawal leaves no dataLayer behind", (await page.evaluate(() => typeof window.dataLayer)) === "undefined");
  check("the privacy bar reports analytics off", says(await stripText(page), "analytics: off"));
  check("the banner stays closed after withdrawal", !(await banner(page).isVisible()));

  await context.close();

  // ---- E: a visitor who rejects immediately -----------------------------
  console.log("note fresh visitor -> reject -> reload");
  const rejecting = await browser.newContext({ viewport: { width: 1440, height: 900 }, reducedMotion: "reduce" });
  await blockMeasurement(rejecting);
  const rejectPage = await newTrackedPage(rejecting, options.baseUrl);
  await rejectButton(rejectPage.page).click();
  await rejectPage.page.waitForTimeout(2500);
  check("rejecting requests nothing", analyticsRequests(rejectPage.requests).length === 0, `${analyticsRequests(rejectPage.requests).length} requests`);
  check("rejecting stores the denial", (await storedChoice(rejectPage.page)) === STORAGE_DENIED);

  await rejectPage.page.reload({ waitUntil: "domcontentloaded", timeout: 45000 });
  await rejectPage.page.waitForTimeout(3000);
  check("a rejection survives a reload", analyticsRequests(rejectPage.requests).length === 0);
  check("a rejected visitor is not asked again", !(await banner(rejectPage.page).isVisible()));
  check("a rejected visitor still has the way back in", await rejectPage.page.getByRole("button", { name: "Change consent" }).isVisible());
  await rejecting.close();
} finally {
  await browser.close();
}

const pausedNote = skipped === 0 ? "" : `  ${skipped} skipped (analytics paused).`;
console.log(
  failures === 0
    ? `\n${checks} checks passed.${pausedNote}`
    : `\n${failures} of ${checks} checks failed.${pausedNote}`,
);

process.exit(failures === 0 ? 0 : 1);
