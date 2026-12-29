/**
 * Emits WCAG_AUDIT_VERIFIED only when every Playwright test passes cleanly.
 */
export default class WcagAuditReporter {
  onEnd(result) {
    if (result.status === 'passed') {
      console.log('WCAG_AUDIT_VERIFIED');
    }
  }
}
