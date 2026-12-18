import type { Locator, Page, TestInfo } from '@playwright/test';

export const DIAGNOSTIC_SCREENSHOTS =
  process.env.POBR_E2E_SCREENSHOTS === '1' || Boolean(process.env.LAYOUT_REVIEW_PHASE);

/** Capture a non-assertion diagnostic screenshot only when opted in (`POBR_E2E_SCREENSHOTS=1`). */
export async function diagnosticScreenshot(
  target: Page | Locator,
  options: Parameters<Page['screenshot']>[0] & Parameters<Locator['screenshot']>[0],
): Promise<void> {
  if (!DIAGNOSTIC_SCREENSHOTS) return;
  await target.screenshot(options);
}

/** Attach a non-assertion diagnostic screenshot to the Playwright report only when opted in. */
export async function attachDiagnosticScreenshot(
  page: Page,
  testInfo: TestInfo,
  name: string,
): Promise<void> {
  if (!DIAGNOSTIC_SCREENSHOTS) return;
  await testInfo.attach(name, { body: await page.screenshot(), contentType: 'image/png' });
}
