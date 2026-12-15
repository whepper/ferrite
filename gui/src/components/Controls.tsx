import { ChevronDown } from "lucide-react";
import { useEffect, useId, useState } from "react";

export interface SegmentOption<T extends string | number> {
  value: T;
  label: string;
  title?: string;
}

interface SegmentedProps<T extends string | number> {
  value: T;
  options: SegmentOption<T>[];
  onChange: (value: T) => void;
  disabled?: boolean;
  ariaLabel: string;
  className?: string;
}

/** Native radio group styled as a macOS segmented control. */
export function Segmented<T extends string | number>({
  value,
  options,
  onChange,
  disabled = false,
  ariaLabel,
  className = "",
}: SegmentedProps<T>) {
  const name = useId();
  return (
    <div
      className={`segmented ${className}`}
      role="radiogroup"
      aria-label={ariaLabel}
      aria-disabled={disabled || undefined}
    >
      {options.map((option) => {
        const selected = option.value === value;
        return (
          <label
            key={String(option.value)}
            className={`segment ${selected ? "is-selected" : ""} ${disabled ? "is-disabled" : ""}`}
            title={option.title}
          >
            <input
              type="radio"
              name={name}
              value={String(option.value)}
              checked={selected}
              disabled={disabled}
              onChange={() => onChange(option.value)}
            />
            <span>{option.label}</span>
          </label>
        );
      })}
    </div>
  );
}

interface SwitchProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label: string;
  disabled?: boolean;
  id?: string;
}

/** macOS-style switch with a real switch role and button keyboard behavior. */
export function Switch({ checked, onChange, label, disabled = false, id }: SwitchProps) {
  return (
    <button
      id={id}
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      className={`switch ${checked ? "is-on" : ""}`}
      disabled={disabled}
      onClick={() => onChange(!checked)}
    >
      <span className="switch-thumb" aria-hidden="true" />
    </button>
  );
}

interface NumberFieldProps {
  label: string;
  value: number;
  onChange: (value: number) => void;
  min?: number;
  max?: number;
  step?: number;
  suffix?: string;
  disabled?: boolean;
  integer?: boolean;
  errorText?: string;
  compact?: boolean;
}

/**
 * Commits valid numbers immediately while keeping an editable text draft.
 * Invalid or empty drafts flag the field and restore the committed value on
 * blur, so the saved settings can never contain an out-of-range number.
 */
export function NumberField({
  label,
  value,
  onChange,
  min,
  max,
  step = 1,
  suffix,
  disabled = false,
  integer = false,
  errorText = "Enter a valid value.",
  compact = false,
}: NumberFieldProps) {
  const id = useId();
  const format = (next: number) => String(next);
  const [draft, setDraft] = useState(format(value));
  const [focused, setFocused] = useState(false);
  const [invalid, setInvalid] = useState(false);

  useEffect(() => {
    if (!focused) {
      setDraft(format(value));
      setInvalid(false);
    }
  }, [value, focused]);

  const validate = (text: string): number | null => {
    if (text.trim() === "") return null;
    const parsed = Number(text);
    if (!Number.isFinite(parsed)) return null;
    if (integer && !Number.isInteger(parsed)) return null;
    if (min !== undefined && parsed < min) return null;
    if (max !== undefined && parsed > max) return null;
    return parsed;
  };

  const nudge = (direction: 1 | -1) => {
    if (disabled) return;
    const base = validate(draft) ?? value;
    const epsilon = integer ? 1 : step;
    let next = integer
      ? base + direction * epsilon
      : Number((base + direction * epsilon).toFixed(6));
    if (min !== undefined) next = Math.max(min, next);
    if (max !== undefined) next = Math.min(max, next);
    setDraft(format(next));
    setInvalid(false);
    if (next !== value) onChange(next);
  };

  return (
    <div className={`number-field-wrap ${compact ? "is-compact" : ""}`}>
      <div className={`number-field ${invalid ? "is-invalid" : ""} ${disabled ? "is-disabled" : ""}`}>
        <input
          id={id}
          type="text"
          inputMode="decimal"
          role="spinbutton"
          aria-label={label}
          aria-valuemin={min}
          aria-valuemax={max}
          aria-valuenow={Number.isFinite(value) ? value : undefined}
          aria-invalid={invalid || undefined}
          value={draft}
          disabled={disabled}
          onFocus={() => setFocused(true)}
          onChange={(event) => {
            const text = event.target.value;
            setDraft(text);
            const parsed = validate(text);
            if (parsed === null) {
              setInvalid(true);
              return;
            }
            setInvalid(false);
            if (parsed !== value) onChange(parsed);
          }}
          onBlur={() => {
            setFocused(false);
            if (invalid) {
              setDraft(format(value));
              setInvalid(false);
            } else {
              const parsed = validate(draft);
              if (parsed === null) setDraft(format(value));
              else setDraft(format(parsed));
            }
          }}
        />
        <span className="number-steppers" aria-hidden="true">
          <button type="button" tabIndex={-1} disabled={disabled} onClick={() => nudge(1)}>
            +
          </button>
          <button type="button" tabIndex={-1} disabled={disabled} onClick={() => nudge(-1)}>
            −
          </button>
        </span>
        {suffix ? <span className="number-suffix">{suffix}</span> : null}
      </div>
      {invalid ? (
        <span className="field-error" role="alert">
          {errorText}
        </span>
      ) : null}
    </div>
  );
}

interface SelectFieldProps<T extends string> {
  value: T;
  options: { value: T; label: string }[];
  onChange: (value: T) => void;
  ariaLabel: string;
  disabled?: boolean;
}

export function SelectField<T extends string>({
  value,
  options,
  onChange,
  ariaLabel,
  disabled = false,
}: SelectFieldProps<T>) {
  return (
    <div className={`select-field ${disabled ? "is-disabled" : ""}`}>
      <select
        aria-label={ariaLabel}
        value={value}
        disabled={disabled}
        onChange={(event) => onChange(event.target.value as T)}
      >
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </select>
      <ChevronDown size={14} strokeWidth={2} aria-hidden="true" />
    </div>
  );
}
