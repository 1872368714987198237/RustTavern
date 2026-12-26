import { CLIENT_VERSION, displayVersion } from '../../../script.js';
import {
    getClientVersion as getBridgeClientVersion,
    getRustTavernSettings,
    openExternalUrl,
    updateRustTavernSettings,
} from '../../../host-bridge.js';
import { renderExtensionTemplateAsync } from '../../extensions.js';
import { translate } from '../../i18n.js';
import { POPUP_TYPE, Popup } from '../../popup.js';
import { extractErrorText, toUserFacingErrorText } from '../../util/user-facing-error.js';
import { getActiveIosPolicyCapabilities } from '../../rusttavern/ios-policy.js';

const MODULE_NAME = 'rusttavern-version';
const LINKS = Object.freeze({
    authorName: 'Darkatse',
    repositoryUrl: 'https://github.com/559889a/RustTavern',
});

const UNKNOWN_VALUE = 'UNKNOWN';
const UPDATE_DISABLED_MESSAGE = '云端自动更新检查已禁用，请从 GitHub Releases 手动下载更新。';

let rustTavernSettingsCache = null;
let rustTavernSettingsPromise = null;
let versionInfoCache = null;
let versionInfoPromise = null;

function resolveIosUpdateCapabilities() {
    return getActiveIosPolicyCapabilities()?.updates ?? null;
}

function resolveIosAboutCapabilities() {
    return getActiveIosPolicyCapabilities()?.about ?? null;
}

function localize(key, fallback) {
    return translate(fallback, key);
}

function localizeTemplate(key, fallback, ...values) {
    const template = localize(key, fallback);
    return template.replace(/\$\{(\d+)\}/g, (_, index) => String(values[Number(index)] ?? ''));
}

function extractCompatVersion(agent) {
    const segments = String(agent || '')
        .split(':')
        .map(segment => segment.trim())
        .filter(Boolean);

    return segments.length >= 2 ? segments[1] : UNKNOWN_VALUE;
}

function getFallbackVersion() {
    const normalized = String(displayVersion || '')
        .replace(/^RustTavern\s*/i, '')
        .trim();

    return normalized || UNKNOWN_VALUE;
}

function buildVersionInfo(payload = null) {
    const agent = typeof payload?.agent === 'string' && payload.agent.trim()
        ? payload.agent.trim()
        : (String(CLIENT_VERSION || '').trim() || 'SillyTavern:UNKNOWN:RustTavern');

    const packageVersion = typeof payload?.productVersion === 'string' && payload.productVersion.trim()
        ? payload.productVersion.trim()
        : (typeof payload?.pkgVersion === 'string' && payload.pkgVersion.trim()
            ? payload.pkgVersion.trim()
            : getFallbackVersion());

    const gitBranch = typeof payload?.gitBranch === 'string' ? payload.gitBranch.trim() : '';
    const gitRevision = typeof payload?.gitRevision === 'string' ? payload.gitRevision.trim() : '';
    const gitInfo = gitBranch && gitRevision
        ? `${gitBranch} (${gitRevision})`
        : (gitBranch || gitRevision || 'N/A');

    const compatVersion = extractCompatVersion(agent);
    const compatBaseline = `SillyTavern ${compatVersion}`;
    const defaultUpdateChannel = payload?.defaultUpdateChannel === 'canary' ? 'canary' : 'stable';

    return {
        packageVersion,
        compatBaseline,
        gitInfo,
        gitRevision,
        defaultUpdateChannel,
    };
}

async function resolveVersionInfo() {
    if (versionInfoCache) {
        return versionInfoCache;
    }

    if (!versionInfoPromise) {
        versionInfoPromise = getBridgeClientVersion()
            .then(buildVersionInfo)
            .catch((error) => {
                console.warn('RustTavern version extension fallback:', error);
                return buildVersionInfo();
            })
            .then((info) => {
                versionInfoCache = info;
                return info;
            })
            .finally(() => {
                versionInfoPromise = null;
            });
    }

    return versionInfoPromise;
}

function renderVersionInfo(info) {
    $('#rusttavern_version_number').text(info.packageVersion);
    $('#rusttavern_compat_version').text(info.compatBaseline);
    $('#rusttavern_git_info').text(info.gitInfo);
}

async function onExportDebugBundleClick() {
    const $btn = $('#rusttavern_export_debug_bundle');
    const $icon = $btn.find('i');
    const $text = $btn.find('span');
    const defaultText = String($text.data('defaultLabel') || $text.text()).trim();

    $text.data('defaultLabel', defaultText);
    $icon.addClass('fa-spin');
    $text.text(localize('ttv_version.exporting_bundle', 'Exporting...'));
    $btn.prop('disabled', true);

    try {
        const devApi = window.__RUSTTAVERN__?.api?.dev;
        if (!devApi || typeof devApi.exportBundle !== 'function') {
            throw new Error('RustTavern host dev API exportBundle is unavailable');
        }

        const savedPath = await devApi.exportBundle();

        globalThis.toastr?.success?.(localize('ttv_version.export_success', 'Export completed.'));
        await new Popup(savedPath, POPUP_TYPE.TEXT, localize('ttv_version.export_debug_bundle', 'Export Debug Bundle'), {
            okButton: localize('ttv_version.ok', 'OK'),
            allowVerticalScrolling: true,
            wide: true,
            large: false,
        }).show();
    } catch (error) {
        console.error('RustTavern debug bundle export failed:', error);
        globalThis.toastr?.error?.(
            localizeTemplate(
                'ttv_version.export_failed',
                'Failed to export debug bundle: ${0}',
                toUserFacingErrorText(error) || extractErrorText(error),
            ),
        );
    } finally {
        $icon.removeClass('fa-spin');
        $text.text(defaultText);
        $btn.prop('disabled', false);
    }
}

async function openVersionUrl(url) {
    try {
        await openExternalUrl(url);
    } catch (error) {
        globalThis.toastr?.error?.(
            localizeTemplate(
                'ttv_version.open_link_failed',
                'Failed to open link: ${0}',
                toUserFacingErrorText(error) || extractErrorText(error),
            ),
        );
        throw error;
    }
}

function shouldInterceptExternalLink(event) {
    return event.button === 0
        && !event.metaKey
        && !event.ctrlKey
        && !event.shiftKey
        && !event.altKey;
}

function onExternalLinkClick(event) {
    if (!shouldInterceptExternalLink(event)) {
        return;
    }

    const href = String(event.currentTarget?.href || '').trim();
    if (!href) {
        return;
    }

    event.preventDefault();
    void openVersionUrl(href);
}

/**
 * Legacy cloud auto-update checking is intentionally disabled: the desktop and
 * mobile packages are distributed via GitHub Releases. Clicking the button
 * only shows a calm local hint and never performs an outbound request.
 */
function onCheckUpdateClick() {
    globalThis.toastr?.info?.(
        localize('ttv_version.check_update_disabled', UPDATE_DISABLED_MESSAGE),
    );
}

async function getRustTavernSettingsState() {
    if (rustTavernSettingsCache) {
        return rustTavernSettingsCache;
    }

    if (!rustTavernSettingsPromise) {
        rustTavernSettingsPromise = getRustTavernSettings()
            .then((settings) => {
                rustTavernSettingsCache = settings;
                return settings;
            })
            .finally(() => {
                rustTavernSettingsPromise = null;
            });
    }

    return rustTavernSettingsPromise;
}

function renderChannelHint(channel) {
    const hint = document.getElementById('ttv-channel-hint');
    if (!(hint instanceof HTMLElement)) {
        return;
    }

    const isCanary = channel === 'canary';
    hint.classList.toggle('ttv-hint-canary', isCanary);
    hint.textContent = isCanary
        ? localize('ttv_version.channel_hint_canary', 'Frequent preview builds; may be unstable.')
        : localize('ttv_version.channel_hint_stable', 'Recommended for most users.');
}

function renderChannel(channel) {
    const radio = document.querySelector(`input[name="rusttavern_update_channel"][value="${channel}"]`);
    if (radio instanceof HTMLInputElement) {
        radio.checked = true;
    }

    const isCanary = channel === 'canary';
    const currentName = document.getElementById('ttv-channel-current-name');
    if (currentName instanceof HTMLElement) {
        currentName.classList.toggle('ttv-canary', isCanary);
        currentName.textContent = isCanary
            ? localize('ttv_version.channel_canary', 'Canary')
            : localize('ttv_version.channel_stable', 'Stable');
    }

    renderChannelHint(channel);
}

function setChannelBodyOpen(open) {
    $('#ttv-channel-toggle').attr('aria-expanded', String(open)).toggleClass('open', open);
    const $body = $('#ttv-channel-body');
    $body.stop();
    if (open) {
        $body.slideDown(200);
    } else {
        $body.slideUp(200);
    }
}

function onChannelToggleClick() {
    const open = $('#ttv-channel-toggle').attr('aria-expanded') === 'true';
    setChannelBodyOpen(!open);
}

function setChannelInputsDisabled(disabled) {
    document.querySelectorAll('input[name="rusttavern_update_channel"]').forEach((input) => {
        if (input instanceof HTMLInputElement) {
            input.disabled = disabled;
        }
    });
}

async function onUpdateChannelChange(event) {
    const input = event.currentTarget;
    if (!(input instanceof HTMLInputElement)) {
        return;
    }

    const nextChannel = input.value;
    const previousChannel = rustTavernSettingsCache?.updates?.channel
        || versionInfoCache?.defaultUpdateChannel
        || 'stable';
    setChannelInputsDisabled(true);

    try {
        const settings = await getRustTavernSettingsState();
        rustTavernSettingsCache = await updateRustTavernSettings({
            updates: {
                channel: nextChannel,
                startup_popup: settings.updates.startup_popup,
            },
        });
        renderChannel(nextChannel);
        setChannelBodyOpen(false);
    } catch (error) {
        renderChannel(previousChannel);
        globalThis.toastr?.error?.(
            localizeTemplate(
                'ttv_version.channel_save_failed',
                'Failed to save update channel: ${0}',
                toUserFacingErrorText(error) || extractErrorText(error),
            ),
        );
    } finally {
        setChannelInputsDisabled(false);
    }
}

jQuery(async () => {
    const container = $('#rusttavern_version_container');
    if (!container.length) {
        return;
    }

    const html = await renderExtensionTemplateAsync(MODULE_NAME, 'settings', LINKS);
    container.append(html);
    $('#rusttavern_export_debug_bundle').on('click', () => void onExportDebugBundleClick());

    const aboutCaps = resolveIosAboutCapabilities();
    if (aboutCaps && aboutCaps.git_info === false) {
        const gitRow = document.getElementById('ttv-git-row');
        if (!(gitRow instanceof HTMLElement)) {
            throw new Error('[RustTavern][iOSPolicy] ttv-git-row not found');
        }
        gitRow.hidden = true;
    }

    const updateCaps = resolveIosUpdateCapabilities();
    if (updateCaps && updateCaps.manual_check === false) {
        $('#rusttavern_check_update').remove();

        const channelRow = document.getElementById('ttv-channel-row');
        if (!(channelRow instanceof HTMLElement)) {
            throw new Error('[RustTavern][iOSPolicy] ttv-channel-row not found');
        }
        channelRow.hidden = true;

        const compatRow = document.getElementById('ttv-compat-row');
        if (!(compatRow instanceof HTMLElement)) {
            throw new Error('[RustTavern][iOSPolicy] ttv-compat-row not found');
        }
        compatRow.hidden = true;
    } else {
        $('#rusttavern_check_update').on('click', onCheckUpdateClick);
    }
    container.on('click', 'a[target="_blank"]', onExternalLinkClick);

    const [versionInfo, settings] = await Promise.all([
        resolveVersionInfo(),
        getRustTavernSettingsState(),
    ]);
    renderVersionInfo(versionInfo);
    renderChannel(settings?.updates?.channel || versionInfo.defaultUpdateChannel);
    $('#ttv-channel-toggle').on('click', onChannelToggleClick);
    container.find('input[name="rusttavern_update_channel"]').on('change', onUpdateChannelChange);
});
