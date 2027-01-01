<script lang="ts">
  import { onMount } from "svelte";
  import { LogReader, downloadAppLogs, filterLogEntries, type LogEntry, type LogStats } from "../logging/index.ts";
  import { t } from "../i18n.ts";

  export let appId: string;
  export let appName: string;

  let logs: LogEntry[] = [];
  let stats: LogStats | null = null;
  let filteredLogs: LogEntry[] = [];
  let loading = true;
  let expandedIndex: number | null = null;
  let currentPage = 0;
  const itemsPerPage = 50;

  let filterOpen = false;
  let dateFrom = "";
  let dateTo = "";
  let selectedOperations: string[] = [];
  let selectedResults: string[] = [];
  let searchQuery = "";
  let clearConfirmOpen = false;

  const operations = ["check", "download", "install", "update", "uninstall", "error"];
  const results = ["success", "failure", "skipped"];

  onMount(async () => {
    await loadLogs();
  });

  async function loadLogs() {
    loading = true;
    try {
      const reader = await LogReader.create();
      logs = await reader.readAppLogs(appId, 10000);
      stats = await reader.getLogStats(appId);
      applyFilters();
    } catch (error) {
      console.error("Failed to load logs:", error);
    } finally {
      loading = false;
    }
  }

  function applyFilters() {
    filteredLogs = filterLogEntries(logs, {
      dateFrom,
      dateTo,
      operations: selectedOperations,
      results: selectedResults,
      search: searchQuery,
    });
    currentPage = 0;
  }

  function formatDate(timestamp: string): string {
    const date = new Date(timestamp);
    return date.toLocaleString();
  }

  function formatDuration(seconds?: number): string {
    if (!seconds) return "-";
    return `${seconds.toFixed(1)}s`;
  }

  function formatSize(bytes?: number): string {
    if (!bytes) return "-";
    if (bytes < 1024) return `${bytes}B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)}KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)}MB`;
  }

  function getResultColor(result: string): string {
    switch (result) {
      case "success":
        return "var(--md-sys-color-tertiary)";
      case "failure":
        return "var(--md-sys-color-error)";
      case "skipped":
        return "var(--md-sys-color-outline)";
      default:
        return "var(--md-sys-color-outline)";
    }
  }

  function toggleOperation(op: string) {
    if (selectedOperations.includes(op)) {
      selectedOperations = selectedOperations.filter((o) => o !== op);
    } else {
      selectedOperations = [...selectedOperations, op];
    }
    applyFilters();
  }

  function toggleResult(res: string) {
    if (selectedResults.includes(res)) {
      selectedResults = selectedResults.filter((r) => r !== res);
    } else {
      selectedResults = [...selectedResults, res];
    }
    applyFilters();
  }

  function handleSearch(e: Event) {
    searchQuery = (e.target as HTMLInputElement).value;
    applyFilters();
  }

  function copyLog(log: LogEntry) {
    navigator.clipboard.writeText(JSON.stringify(log, null, 2));
  }

  async function exportLogs(format: "csv" | "json") {
    try {
      await downloadAppLogs(appId, appName, format);
    } catch (error) {
      console.error("Export failed:", error);
    }
  }

  function openClearConfirm() {
    clearConfirmOpen = true;
  }

  async function confirmClearLogs() {
    clearConfirmOpen = false;
    try {
      const reader = await LogReader.create();
      await reader.clearLogs(appId);
      await loadLogs();
    } catch (error) {
      console.error("Clear failed:", error);
    }
  }

  function cancelClearLogs() {
    clearConfirmOpen = false;
  }

  $: paginatedLogs = filteredLogs.slice(currentPage * itemsPerPage, (currentPage + 1) * itemsPerPage);
  $: totalPages = Math.ceil(filteredLogs.length / itemsPerPage);
</script>

<div class="log-viewer">
  {#if loading}
    <div class="loading">{t("logging.loading")}</div>
  {:else if !stats}
    <div class="empty">{t("logging.noLogsAvailable")}</div>
  {:else}
    <div class="log-header">
      <div class="log-actions">
        <input
          type="text"
          placeholder={t("logging.searchPlaceholder")}
          class="search-input"
          on:input={handleSearch}
          value={searchQuery}
        />
        <button class="action-btn" type="button" on:click={() => (filterOpen = !filterOpen)} aria-label={t("logging.filters")}>
          <md-icon>tune</md-icon>
        </button>
        <button class="action-btn" type="button" on:click={() => exportLogs("json")} aria-label={t("logging.exportJson")}>
          <md-icon>description</md-icon>
        </button>
        <button class="action-btn" type="button" on:click={() => exportLogs("csv")} aria-label={t("logging.exportCsv")}>
          <md-icon>table_chart</md-icon>
        </button>
        <button class="action-btn destructive" type="button" on:click={openClearConfirm} aria-label={t("logging.clearLogs")}>
          <md-icon>delete</md-icon>
        </button>
      </div>
    </div>

    {#if filterOpen}
      <div class="filters">
        <div class="filter-group">
          <label>{t("logging.dateRange")}</label>
          <input type="date" bind:value={dateFrom} on:change={applyFilters} />
          <input type="date" bind:value={dateTo} on:change={applyFilters} />
        </div>

        <div class="filter-group">
          <label>{t("logging.operations")}</label>
          <div class="filter-options">
            {#each operations as op}
              <label class="checkbox-label">
                <input
                  type="checkbox"
                  checked={selectedOperations.includes(op)}
                  on:change={() => toggleOperation(op)}
                />
                <span>{op}</span>
              </label>
            {/each}
          </div>
        </div>

        <div class="filter-group">
          <label>{t("logging.results")}</label>
          <div class="filter-options">
            {#each results as res}
              <label class="checkbox-label">
                <input
                  type="checkbox"
                  checked={selectedResults.includes(res)}
                  on:change={() => toggleResult(res)}
                />
                <span>{res}</span>
              </label>
            {/each}
          </div>
        </div>
      </div>
    {/if}

    <div class="logs-list">
      {#if paginatedLogs.length === 0}
        <div class="empty">{t("logging.noLogsMatchFilters")}</div>
      {:else}
        <table class="logs-table">
          <thead>
            <tr>
              <th>{t("logging.colTimestamp")}</th>
              <th>{t("logging.colOperation")}</th>
              <th>{t("logging.colResult")}</th>
              <th>{t("logging.colMessage")}</th>
              <th>{t("logging.colActions")}</th>
            </tr>
          </thead>
          <tbody>
            {#each paginatedLogs as log, idx}
              <tr class="log-row">
                <td class="timestamp">{formatDate(log.timestamp)}</td>
                <td class="operation">{log.operation}</td>
                <td class="result">
                  <span class="result-badge" style="color: {getResultColor(log.result)}">
                    {log.result}
                  </span>
                </td>
                <td class="message">{log.errorMessage || log.notes || "-"}</td>
                <td class="actions">
                  <md-icon-button
                    class="expand-btn"
                    on:click={() => (expandedIndex = expandedIndex === idx ? null : idx)}
                    aria-label={t("logging.expandDetails")}
                  >
                    <md-icon>{expandedIndex === idx ? "expand_less" : "expand_more"}</md-icon>
                  </md-icon-button>
                  <md-icon-button class="copy-btn" on:click={() => copyLog(log)} aria-label={t("logging.copyToClipboard")}>
                    <md-icon>content_copy</md-icon>
                  </md-icon-button>
                </td>
              </tr>
              {#if expandedIndex === idx}
                <tr class="log-details">
                  <td colspan="5">
                    <div class="details-content">
                      <dl>
                        {#if log.installedVersion}
                          <dt>{t("logging.detailInstalledVersion")}</dt>
                          <dd>{log.installedVersion}</dd>
                        {/if}
                        {#if log.availableVersion}
                          <dt>{t("logging.detailAvailableVersion")}</dt>
                          <dd>{log.availableVersion}</dd>
                        {/if}
                        {#if log.updateMethod}
                          <dt>{t("logging.detailUpdateMethod")}</dt>
                          <dd>{log.updateMethod}</dd>
                        {/if}
                        {#if log.downloadSize}
                          <dt>{t("logging.detailDownloadSize")}</dt>
                          <dd>{formatSize(log.downloadSize)}</dd>
                        {/if}
                        {#if log.downloadDuration}
                          <dt>{t("logging.detailDuration")}</dt>
                          <dd>{formatDuration(log.downloadDuration)}</dd>
                        {/if}
                        {#if log.checksumValid !== undefined}
                          <dt>{t("logging.detailChecksumValid")}</dt>
                          <dd>{log.checksumValid ? t("logging.yes") : t("logging.no")}</dd>
                        {/if}
                        {#if log.errorMessage}
                          <dt>{t("logging.detailError")}</dt>
                          <dd class="error-text">{log.errorMessage}</dd>
                        {/if}
                      </dl>
                    </div>
                  </td>
                </tr>
              {/if}
            {/each}
          </tbody>
        </table>
      {/if}
    </div>

    {#if totalPages > 1}
      <div class="pagination">
        <button
          disabled={currentPage === 0}
          on:click={() => (currentPage = currentPage - 1)}
        >
          {t("logging.previous")}
        </button>
        <span>{t("logging.pageOf", { current: currentPage + 1, total: totalPages })}</span>
        <button
          disabled={currentPage === totalPages - 1}
          on:click={() => (currentPage = currentPage + 1)}
        >
          {t("logging.next")}
        </button>
      </div>
    {/if}
  {/if}

  {#if clearConfirmOpen}
    <div class="confirm-overlay">
      <div class="confirm-dialog">
        <h3>{t("logging.confirmClearTitle")}</h3>
        <p>{t("logging.confirmClearBody", { appName })}</p>
        <div class="confirm-actions">
          <button type="button" on:click={cancelClearLogs}>{t("logging.cancel")}</button>
          <button type="button" class="destructive" on:click={confirmClearLogs}>{t("logging.confirmClearAction")}</button>
        </div>
      </div>
    </div>
  {/if}
</div>

<style>
  .log-viewer {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .loading,
  .empty {
    padding: 32px;
    text-align: center;
    color: var(--md-sys-color-outline);
  }

  .log-header {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .log-actions {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }

  .search-input {
    flex: 1;
    min-width: 200px;
    padding: 8px;
    border: 1px solid var(--md-sys-color-outline);
    border-radius: 4px;
    font-size: 14px;
  }

  .action-btn {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 16px;
    border: 1px solid var(--md-sys-color-outline);
    background: var(--md-sys-color-surface);
    border-radius: 4px;
    cursor: pointer;
    font-size: 14px;
    transition: background-color 0.2s, border-color 0.2s;
    color: var(--md-sys-color-on-surface);
  }

  .action-btn:hover {
    background: var(--md-sys-color-surface-bright);
    border-color: var(--md-sys-color-primary);
  }

  .action-btn:active {
    background: var(--md-sys-color-surface-dim);
  }

  .action-btn.destructive {
    border-color: var(--md-sys-color-error);
    color: var(--md-sys-color-error);
  }

  .action-btn.destructive:hover {
    background: rgba(var(--md-sys-color-error), 0.1);
  }

  .action-btn md-icon {
    font-size: 20px;
  }

  .filters {
    padding: 16px;
    background: var(--md-sys-color-surface-dim);
    border-radius: 8px;
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
    gap: 16px;
  }

  .filter-group {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .filter-group label {
    font-weight: 500;
    font-size: 14px;
  }

  .filter-group input[type="date"] {
    padding: 8px;
    border: 1px solid var(--md-sys-color-outline);
    border-radius: 4px;
    font-size: 14px;
  }

  .filter-options {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .checkbox-label {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 14px;
    cursor: pointer;
  }

  .checkbox-label input {
    cursor: pointer;
  }

  .logs-list {
    border: 1px solid var(--md-sys-color-outline);
    border-radius: 8px;
    overflow: hidden;
  }

  .logs-table {
    width: 100%;
    border-collapse: collapse;
    font-size: 13px;
    font-family: "Roboto Mono", monospace;
    background: var(--md-sys-color-surface-dim);
  }

  .logs-table thead {
    background: var(--md-sys-color-surface-dim);
    border-bottom: 2px solid var(--md-sys-color-outline);
  }

  .logs-table th {
    padding: 12px;
    text-align: left;
    font-weight: 700;
    color: var(--md-sys-color-outline);
    text-transform: uppercase;
    letter-spacing: .4px;
  }

  .logs-table td {
    padding: 12px;
    border-bottom: 1px solid var(--md-sys-color-outline-variant);
  }

  .log-row {
    transition: background-color 0.15s;
  }

  .log-row:hover {
    background: var(--md-sys-color-surface) !important;
  }

  .timestamp {
    white-space: nowrap;
    font-family: "Roboto Mono", monospace;
    color: var(--md-sys-color-primary);
  }

  .operation {
    text-transform: uppercase;
    font-weight: 600;
    letter-spacing: .4px;
  }

  .result-badge {
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: .4px;
  }

  .message {
    max-width: 300px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: "Roboto Mono", monospace;
    font-size: 12px;
    opacity: 0.8;
  }

  .actions {
    display: flex;
    gap: 4px;
  }

  :global(.expand-btn),
  :global(.copy-btn) {
    padding: 4px 8px;
    background: none;
    border: none;
    cursor: pointer;
  }

  :global(.expand-btn:hover),
  :global(.copy-btn:hover) {
    opacity: 0.7;
  }

  .log-details {
    background: var(--md-sys-color-surface-dim);
  }

  .details-content {
    padding: 16px;
  }

  .details-content dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 8px 16px;
  }

  .details-content dt {
    font-weight: 600;
    color: var(--md-sys-color-outline);
  }

  .details-content dd {
    margin: 0;
    word-break: break-all;
  }

  .error-text {
    color: var(--md-sys-color-error);
    font-family: "Roboto Mono", monospace;
  }

  .pagination {
    display: flex;
    justify-content: center;
    align-items: center;
    gap: 16px;
  }

  .pagination button {
    padding: 8px 16px;
    border: 1px solid var(--md-sys-color-outline);
    background: var(--md-sys-color-surface);
    border-radius: 4px;
    cursor: pointer;
  }

  .pagination button:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .pagination button:hover:not(:disabled) {
    background: var(--md-sys-color-surface-bright);
  }

  .confirm-overlay {
    position: fixed;
    top: 0;
    left: 0;
    right: 0;
    bottom: 0;
    background: #0006;
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 1000;
  }

  .confirm-dialog {
    background: var(--md-sys-color-surface);
    border-radius: 12px;
    padding: 32px;
    max-width: 400px;
    box-shadow: 0 16px 64px #0004;
  }

  .confirm-dialog h3 {
    margin: 0 0 16px 0;
    font-size: 20px;
    color: var(--md-sys-color-on-surface);
  }

  .confirm-dialog p {
    margin: 0 0 24px 0;
    color: var(--md-sys-color-outline);
    line-height: 1.5;
  }

  .confirm-actions {
    display: flex;
    gap: 16px;
    justify-content: flex-end;
  }

  .confirm-actions button {
    padding: 8px 24px;
    border: 1px solid var(--md-sys-color-outline);
    border-radius: 4px;
    background: var(--md-sys-color-surface-dim);
    color: var(--md-sys-color-on-surface);
    cursor: pointer;
    transition: background-color 0.2s;
    font-size: 14px;
  }

  .confirm-actions button:hover {
    background: var(--md-sys-color-surface-bright);
  }

  .confirm-actions button.destructive {
    background: var(--md-sys-color-error);
    color: var(--md-sys-color-on-error);
    border-color: var(--md-sys-color-error);
  }

  .confirm-actions button.destructive:hover {
    background: var(--md-sys-color-error-dim);
  }
</style>
