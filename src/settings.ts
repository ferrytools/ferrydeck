/** Personal app settings, kept on this computer only. */
export interface Settings {
  /** Show RDP sessions in a FerryDeck tab (true) or start the system's RDP client. */
  rdpInTab: boolean;
  /** Connect even if the server's certificate is not trusted or has changed. */
  rdpIgnoreCertificates: boolean;
}

const KEY = "ferrydeck.settings";
const DEFAULTS: Settings = { rdpInTab: true, rdpIgnoreCertificates: false };

export function loadSettings(): Settings {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    return DEFAULTS;
  }
}

export function saveSettings(s: Settings) {
  localStorage.setItem(KEY, JSON.stringify(s));
}
