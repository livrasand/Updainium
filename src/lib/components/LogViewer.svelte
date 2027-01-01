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
      <div class="search-box">
        <label class="search-input">
          <span class="ms" aria-hidden="true">search</span>
          <input
            type="text"
            placeholder={t("logging.searchPlaceholder")}
            aria-label={t("logging.searchPlaceholder")}
            oninput={handleSearch}
            value={searchQuery}
          />
        </label>
        <div class="control-buttons">
          <md-icon-button type="button" aria-label={t("logging.filters")} data-tooltip={t("logging.filters")} onclick={() => (filterOpen = !filterOpen)}><md-icon>tune</md-icon></md-icon-button>
          <md-icon-button type="button" aria-label={t("logging.exportJson")} data-tooltip={t("logging.exportJson")} onclick={() => exportLogs("json")}><md-icon>description</md-icon></md-icon-button>
          <md-icon-button type="button" aria-label={t("logging.exportCsv")} data-tooltip={t("logging.exportCsv")} onclick={() => exportLogs("csv")}><md-icon>table_chart</md-icon></md-icon-button>
          <md-icon-button type="button" aria-label={t("logging.clearLogs")} data-tooltip={t("logging.clearLogs")} onclick={openClearConfirm}><md-icon>delete</md-icon></md-icon-button>
        </div>
      </div>
    </div>

    {#if filterOpen}
      <div class="filters">
        <div class="filter-group">
          <label>{t("logging.dateRange")}</label>
          <input type="date" bind:value={dateFrom} onchange={applyFilters} />
          <input type="date" bind:value={dateTo} onchange={applyFilters} />
        </div>

        <div class="filter-group">
          <label>{t("logging.operations")}</label>
          <div class="filter-options">
            {#each operations as op}
              <label class="checkbox-label">
                <input
                  type="checkbox"
                  checked={selectedOperations.includes(op)}
                  onchange={() => toggleOperation(op)}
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
                  onchange={() => toggleResult(res)}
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
        <div class="empty">{logs.length === 0 ? t("logging.noActivity") : t("logging.noLogsMatchFilters")}</div>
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
                    onclick={() => (expandedIndex = expandedIndex === idx ? null : idx)}
                    aria-label={t("logging.expandDetails")}
                  >
                    <md-icon>{expandedIndex === idx ? "expand_less" : "expand_more"}</md-icon>
                  </md-icon-button>
                  <md-icon-button class="copy-btn" onclick={() => copyLog(log)} aria-label={t("logging.copyToClipboard")}>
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
          onclick={() => (currentPage = currentPage - 1)}
        >
          {t("logging.previous")}
        </button>
        <span>{t("logging.pageOf", { current: currentPage + 1, total: totalPages })}</span>
        <button
          disabled={currentPage === totalPages - 1}
          onclick={() => (currentPage = currentPage + 1)}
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
          <button type="button" onclick={cancelClearLogs}>{t("logging.cancel")}</button>
          <button type="button" class="destructive" onclick={confirmClearLogs}>{t("logging.confirmClearAction")}</button>
        </div>
      </div>
    </div>
  {/if}
</div>

<style>
  .log-viewer {
    display: flex;
    flex-direction: column;
    gap: var(--space-16);
  }

  .loading,
  .empty {
    padding: var(--space-32);
    text-align: center;
    color: var(--md-sys-color-outline);
  }

  .log-header {
    display: flex;
    flex-direction: column;
    gap: var(--space-16);
  }

  .search-box {
    display: flex; width: 100%; height: 56px; align-items: center; justify-content: space-between; gap: var(--space-8);
    padding: 0 var(--space-8) 0 var(--space-16); border-radius: 28px; background: var(--md-sys-color-surface-container-high); color: var(--md-sys-color-on-surface-variant);
  }
  .search-input { display: flex; min-width: 0; flex: 1 1 auto; align-items: center; gap: var(--space-16); }
  .search-input > .ms { font-size: 22px; color: var(--md-sys-color-on-surface-variant); }
  .search-input input { width: 100%; min-width: 0; border: 0; outline: none; background: transparent; color: var(--md-sys-color-on-surface); font-size: var(--text-headline); }
  .search-input input::placeholder { color: var(--md-sys-color-on-surface-variant); opacity: 1; }
  .control-buttons { display: flex; align-items: center; gap: var(--space-8); }
  .filters {
    padding: var(--space-16);
    background: var(--md-sys-color-surface-dim);
    border-radius: 8px;
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
    gap: var(--space-16);
  }

  .filter-group {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
  }

  .filter-group label {
    font-weight: 500;
    font-size: var(--text-body);
  }

  .filter-group input[type="date"] {
    padding: var(--space-8);
    border: 1px solid var(--md-sys-color-outline);
    border-radius: 4px;
    font-size: var(--text-body);
  }

  .filter-options {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
  }

  .checkbox-label {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    font-size: var(--text-body);
    cursor: pointer;
  }

  .checkbox-label input {
    cursor: pointer;
  }

  .logs-list {
    border-radius: 16px;
    background: var(--md-sys-color-surface-container-high);
    overflow: hidden;
  }

  .logs-table {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--text-body);
    font-family: "Roboto Mono", monospace;
  }

  .logs-table thead {
    background: var(--md-sys-color-surface-dim);
    border-bottom: 2px solid var(--md-sys-color-outline);
  }

  .logs-table th {
    padding: var(--space-16);
    text-align: left;
    font-weight: 500;
    color: var(--md-sys-color-outline);
    text-transform: none;
    letter-spacing: 0;
  }

  .logs-table td {
    padding: var(--space-16);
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
    text-transform: none;
    font-weight: 500;
    letter-spacing: 0;
  }

  .result-badge {
    font-weight: 500;
    text-transform: none;
    letter-spacing: 0;
  }

  .message {
    max-width: 300px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: "Roboto Mono", monospace;
    font-size: var(--text-caption);
    opacity: 0.8;
  }

  .actions {
    display: flex;
    gap: var(--space-8);
  }

  :global(.expand-btn),
  :global(.copy-btn) {
    padding: var(--space-8) var(--space-8);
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
    padding: var(--space-16);
  }

  .details-content dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--space-8) var(--space-16);
  }

  .details-content dt {
    font-weight: 500;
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
    gap: var(--space-16);
  }

  .pagination button {
    padding: var(--space-8) var(--space-16);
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
    padding: var(--space-32);
    max-width: 400px;
    box-shadow: 0 16px 64px #0004;
  }

  .confirm-dialog h3 {
    margin: 0 0 var(--space-16) 0;
    font-size: var(--text-headline);
    color: var(--md-sys-color-on-surface);
  }

  .confirm-dialog p {
    margin: 0 0 var(--space-24) 0;
    color: var(--md-sys-color-outline);
    line-height: 1.5;
  }

  .confirm-actions {
    display: flex;
    gap: var(--space-16);
    justify-content: flex-end;
  }

  .confirm-actions button {
    padding: var(--space-8) var(--space-24);
    border: 1px solid var(--md-sys-color-outline);
    border-radius: 4px;
    background: var(--md-sys-color-surface-dim);
    color: var(--md-sys-color-on-surface);
    cursor: pointer;
    transition: background-color 0.2s;
    font-size: var(--text-body);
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
