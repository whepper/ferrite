import { Lock, RotateCcw } from "lucide-react";
import { memo } from "react";
import type { GuiSettings } from "../types";
import { NumberField, Segmented, SelectField, Switch } from "./Controls";

interface SettingsPanelProps {
  settings: GuiSettings;
  defaults: GuiSettings;
  defaultJobs: number;
  disabled: boolean;
  onChange: (patch: Partial<GuiSettings>) => void;
  onReset: () => void;
}

const VBR_OPTIONS = [1, 2, 3, 4, 5, 6, 7].map((value) => ({
  value,
  label: String(value),
  title:
    value === 6
      ? "VBR-6 — Ferrite default"
      : value === 7
        ? "VBR-7 — Ferrite top tier (opt-in)"
        : `VBR-${value}`,
}));

export const SettingsPanel = memo(function SettingsPanel({
  settings,
  defaults,
  defaultJobs,
  disabled,
  onChange,
  onReset,
}: SettingsPanelProps) {
  const adts = settings.format === "adts";
  const metadataDisabled = disabled || adts;
  const artworkDisabled = metadataDisabled || !settings.writeTags;

  const engineIsFpe = settings.engine === "fpe";
  const perceptualOn = engineIsFpe && settings.usePerceptual;
  const perceptualControlsDisabled = disabled || !perceptualOn;
  const athDisabled = perceptualControlsDisabled || !settings.ath;
  const isDefault = JSON.stringify(settings) === JSON.stringify(defaults);

  return (
    <aside className="inspector" aria-label="Conversion settings">
      <div className="inspector-header">
        <h2>Settings</h2>
        {disabled ? (
          <span className="locked-pill">
            <Lock size={11} strokeWidth={2.2} aria-hidden="true" />
            Locked while converting
          </span>
        ) : null}
      </div>

      <div className="inspector-scroll">
        <section className="setting-section" aria-labelledby="settings-output">
          <h3 id="settings-output">Output</h3>
          <div className="field">
            <Segmented
              ariaLabel="Output format"
              value={settings.format}
              disabled={disabled}
              options={[
                { value: "m4a", label: "M4A" },
                { value: "adts", label: "ADTS" },
              ]}
              onChange={(format) => onChange({ format })}
            />
            <p className="hint">
              {adts
                ? "AAC stream without a container. Tags and cover art do not apply."
                : "AAC in an M4A container. This is the CLI batch default."}
            </p>
          </div>
        </section>

        <section className="setting-section" aria-labelledby="settings-quality">
          <h3 id="settings-quality">Quality</h3>
          <div className="field">
            <Segmented
              ariaLabel="Rate control"
              value={settings.rateMode}
              disabled={disabled}
              options={[
                { value: "vbr", label: "VBR" },
                { value: "bitrate", label: "Bitrate" },
              ]}
              onChange={(rateMode) => onChange({ rateMode })}
            />
            {settings.rateMode === "vbr" ? (
              <>
                <div className="field-label-row">
                  <span className="field-label">VBR profile</span>
                  {settings.vbrProfile === 6 ? <span className="badge">Default</span> : null}
                </div>
                <Segmented
                  ariaLabel="VBR profile"
                  value={settings.vbrProfile}
                  disabled={disabled}
                  options={VBR_OPTIONS}
                  onChange={(vbrProfile) => onChange({ vbrProfile })}
                  className="segmented-six"
                />
                <p className="hint">
                  VBR-6 is the Ferrite default. Higher profiles target higher quality and
                  larger files.
                </p>
              </>
            ) : (
              <>
                <div className="field-label-row">
                  <span className="field-label">Target bitrate</span>
                  <NumberField
                    label="Target bitrate in kbps"
                    value={settings.bitrateKbps}
                    min={16}
                    max={320}
                    integer
                    suffix="kbps"
                    compact
                    disabled={disabled}
                    errorText="Use 16–320 kbps."
                    onChange={(bitrateKbps) => onChange({ bitrateKbps })}
                  />
                </div>
                <p className="hint">
                  Total across all channels. Per-file limits are 16–256 kbps for mono and
                  32–320 kbps for stereo.
                </p>
              </>
            )}
          </div>
        </section>

        <section className="setting-section" aria-labelledby="settings-engine">
          <h3 id="settings-engine">Engine</h3>
          <div className="field">
            <Segmented
              ariaLabel="Psychoacoustic engine"
              value={settings.engine}
              disabled={disabled}
              options={[
                { value: "fpe", label: "FPE" },
                { value: "q31", label: "Q31" },
              ]}
              onChange={(engine) => onChange({ engine })}
            />
            <p className="hint">
              {engineIsFpe
                ? "Floating-point psychoacoustic engine. This is the production default."
                : "Fixed-point reference engine. Perceptual models stay off."}
            </p>

            <div
              className={`subgroup ${perceptualControlsDisabled ? "is-muted" : ""}`}
              aria-label="Perceptual models"
            >
              <div className="subgroup-head">
                <div>
                  <div className="subgroup-title">Perceptual models</div>
                  <div className="subgroup-caption">
                    {!engineIsFpe
                      ? "Unavailable with Q31 — both models stay off."
                      : settings.usePerceptual
                        ? "On by default for FPE. Tune or switch both off."
                        : "Both models are off (baseline FPE output)."}
                  </div>
                </div>
                <Switch
                  label="Use perceptual models"
                  checked={perceptualOn}
                  disabled={disabled || !engineIsFpe}
                  onChange={(usePerceptual) => onChange({ usePerceptual })}
                />
              </div>

              <div className="subgroup-field">
                <div className="field-label-row">
                  <label className="field-label" htmlFor="tonality-slider">
                    Tonality strength
                  </label>
                  <NumberField
                    label="Tonality strength"
                    value={settings.tonality}
                    min={0}
                    max={1}
                    step={0.05}
                    compact
                    disabled={perceptualControlsDisabled}
                    errorText="Use 0.0–1.0."
                    onChange={(tonality) => onChange({ tonality })}
                  />
                </div>
                <input
                  id="tonality-slider"
                  className="slider"
                  type="range"
                  min={0}
                  max={1}
                  step={0.05}
                  value={settings.tonality}
                  disabled={perceptualControlsDisabled}
                  aria-label="Tonality strength slider"
                  onChange={(event) => onChange({ tonality: Number(event.target.value) })}
                />
                <div className="slider-ends" aria-hidden="true">
                  <span>0.0 · off</span>
                  <span>1.0 · full</span>
                </div>
              </div>

              <div className="subgroup-row">
                <div>
                  <div className="field-label">Absolute threshold (ATH)</div>
                  <div className="subgroup-caption">Frequency-dependent hearing threshold.</div>
                </div>
                <Switch
                  label="Use absolute threshold of hearing"
                  checked={perceptualOn && settings.ath}
                  disabled={perceptualControlsDisabled}
                  onChange={(ath) => onChange({ ath })}
                />
              </div>

              <div className="subgroup-row">
                <div>
                  <span className="field-label">Playback reference</span>
                  <div className="subgroup-caption">Level assumed for digital full scale.</div>
                </div>
                <NumberField
                  label="ATH playback reference level in dB SPL"
                  value={settings.athLref}
                  step={1}
                  suffix="dB SPL"
                  compact
                  disabled={athDisabled}
                  errorText="Enter a finite number."
                  onChange={(athLref) => onChange({ athLref })}
                />
              </div>
            </div>
          </div>
        </section>

        <section className="setting-section" aria-labelledby="settings-metadata">
          <h3 id="settings-metadata">Metadata &amp; artwork</h3>
          <div className="field">
            <div className="switch-row">
              <div>
                <div className="field-label">Write metadata tags</div>
                <div className="hint">Title, artist, album, track, loudness, and more.</div>
              </div>
              <Switch
                label="Write metadata tags"
                checked={settings.writeTags && !adts}
                disabled={metadataDisabled}
                onChange={(writeTags) => onChange({ writeTags })}
              />
            </div>
            <div className="field-stack">
              <div className="field-label-row">
                <span className="field-label">Cover art</span>
              </div>
              <Segmented
                ariaLabel="Cover art handling"
                value={settings.coverArt}
                disabled={artworkDisabled}
                options={[
                  { value: "embedded", label: "Embedded" },
                  { value: "external", label: "External" },
                  { value: "both", label: "Both" },
                ]}
                onChange={(coverArt) => onChange({ coverArt })}
                className="segmented-three"
              />
              <p className="hint">
                {adts
                  ? "ADTS carries no cover art."
                  : !settings.writeTags
                    ? "Turn on metadata tags to use cover art."
                    : settings.coverArt === "embedded"
                      ? "Embed selected artwork in the M4A file (default)."
                      : settings.coverArt === "external"
                        ? "Write cover.jpg or cover.png beside the audio instead of embedding."
                        : "Embed the same selected artwork and write it beside the audio."}
              </p>
            </div>
          </div>
        </section>

        <section className="setting-section" aria-labelledby="settings-signal">
          <h3 id="settings-signal">Sample handling</h3>
          <div className="field">
            <div className="field-label-row">
              <span className="field-label">Dither</span>
              <Segmented
                ariaLabel="Dither policy"
                value={settings.dither}
                disabled={disabled}
                options={[
                  { value: "tpdf", label: "TPDF" },
                  { value: "none", label: "None" },
                ]}
                onChange={(dither) => onChange({ dither })}
                className="segmented-inline"
              />
            </div>
            <p className="hint">
              {settings.dither === "tpdf"
                ? "TPDF is the default for sources wider than 16 bits. 16-bit input is untouched."
                : "Plain truncation for sources wider than 16 bits. Kept for legacy comparisons."}
            </p>

            <div className="field-label-row field-gap">
              <label className="field-label" htmlFor="resample-select">
                Resample Hi-Res audio
              </label>
              <SelectField
                ariaLabel="Resampling policy"
                value={settings.resample}
                disabled={disabled}
                options={[
                  { value: "off", label: "Off (default)" },
                  { value: "auto", label: "Auto" },
                  { value: "44100", label: "44.1 kHz" },
                  { value: "48000", label: "48 kHz" },
                ]}
                onChange={(resample) => onChange({ resample })}
              />
            </div>
            <p className="hint">
              {settings.resample === "off"
                ? "Off rejects sources outside 44.1/48 kHz. 96 kHz and other Hi-Res files need resampling."
                : settings.resample === "auto"
                  ? "Auto keeps 44.1/48 kHz untouched and maps Hi-Res to 44.1 or 48 kHz."
                  : settings.resample === "44100"
                    ? "Convert every source not already at 44.1 kHz to 44.1 kHz."
                    : "Convert every source not already at 48 kHz to 48 kHz."}
            </p>
          </div>
        </section>

        <section className="setting-section" aria-labelledby="settings-batch">
          <h3 id="settings-batch">Batch</h3>
          <div className="field">
            <div className="switch-row">
              <div>
                <div className="field-label">Include subfolders</div>
                <div className="hint">Descend into folders added to the queue.</div>
              </div>
              <Switch
                label="Include subfolders"
                checked={settings.recursive}
                disabled={disabled}
                onChange={(recursive) => onChange({ recursive })}
              />
            </div>
            <div className="switch-row">
              <div>
                <div className="field-label">Skip existing outputs</div>
                <div className="hint">Skip files instead of stopping on an existing destination.</div>
              </div>
              <Switch
                label="Skip existing outputs"
                checked={settings.skipExisting}
                disabled={disabled}
                onChange={(skipExisting) => onChange({ skipExisting })}
              />
            </div>
            <div className="field-stack">
              <div className="field-label-row">
                <span className="field-label">Parallel conversions</span>
                <Segmented
                  ariaLabel="Parallel conversion mode"
                  value={settings.jobsMode}
                  disabled={disabled}
                  options={[
                    { value: "auto", label: "Auto" },
                    { value: "custom", label: "Custom" },
                  ]}
                  onChange={(jobsMode) => onChange({ jobsMode })}
                  className="segmented-inline"
                />
              </div>
              {settings.jobsMode === "custom" ? (
                <div className="jobs-custom-row">
                  <span className="hint">Worker count</span>
                  <NumberField
                    label="Conversion worker count"
                    value={settings.jobs}
                    min={1}
                    integer
                    suffix="workers"
                    compact
                    disabled={disabled}
                    errorText="Use 1 or more."
                    onChange={(jobs) => onChange({ jobs })}
                  />
                </div>
              ) : (
                <p className="hint">
                  Uses all {defaultJobs} logical {defaultJobs === 1 ? "CPU" : "CPUs"}.
                </p>
              )}
            </div>
          </div>
        </section>
      </div>

      <div className="inspector-footer">
        <button
          type="button"
          className="btn btn-ghost reset-button"
          disabled={disabled || isDefault}
          onClick={onReset}
          title="Restore the CLI conversion defaults"
        >
          <RotateCcw size={14} strokeWidth={2} aria-hidden="true" />
          Reset to Defaults
        </button>
      </div>
    </aside>
  );
});
