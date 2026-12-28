import { ChevronDown } from "lucide-react";
import { useId, useRef, useState, type ComponentProps, type KeyboardEvent } from "react";
import { flushSync } from "react-dom";
import { useTranslation } from "react-i18next";
import { PickList } from "@/ui/molecules/pick-list";
import { Popover } from "@/ui/primitives/popover";
import { cn } from "@/ui/utils";

const GAP = 6;
const SCREEN_EDGE = 8;

type Option<Value extends string> = { value: Value; label: string; lang?: string; isDisabled?: boolean };
type SearchSelectProps<Value extends string> = Omit<ComponentProps<"button">, "value" | "onChange" | "type"> & {
  value: Value;
  options: readonly Option<Value>[];
  required?: boolean;
  isMono?: boolean;
  onChange: (value: Value) => void;
};

const isTyping = ({ key, ctrlKey, metaKey, altKey }: KeyboardEvent) =>
  key.length === 1 && key !== " " && !ctrlKey && !metaKey && !altKey;

export function SearchSelect<Value extends string>(props: SearchSelectProps<Value>) {
  const { value, options, required, isMono = false, onChange, className, children, ...buttonProps } = props;
  const { t } = useTranslation();
  const problemId = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const [isOpen, setIsOpen] = useState(false);
  const [offset, setOffset] = useState(GAP);
  const [wasRefused, setWasRefused] = useState(false);
  const current = options.find((option) => option.value === value);
  const label = current?.label ?? value;
  const isMissing = wasRefused && value === "";
  const describedBy = [buttonProps["aria-describedby"], isMissing && problemId].filter(Boolean).join(" ");

  const changeOpen = (open: boolean) => {
    const field = trigger.current;
    const needsKeyboardRoom = matchMedia("(pointer: coarse)").matches;
    if (open && field) setOffset(needsKeyboardRoom ? SCREEN_EDGE - field.getBoundingClientRect().bottom : GAP);
    setIsOpen(open);
  };
  const openWithKey = (event: KeyboardEvent<HTMLButtonElement>) => {
    buttonProps.onKeyDown?.(event);
    const isArrow = event.key === "ArrowDown" || event.key === "ArrowUp";
    if (event.defaultPrevented || isOpen || (!isArrow && !isTyping(event))) return;
    if (isArrow) event.preventDefault();
    flushSync(() => changeOpen(true));
  };
  const pick = (picked: string) => {
    const option = options.find((candidate) => candidate.value === picked);
    setIsOpen(false);
    if (option && option.value !== value) onChange(option.value);
  };
  const keepKeyInside = (event: KeyboardEvent<HTMLElement>) => {
    event.stopPropagation();
    if (isTyping(event) || event.key === "Backspace") event.currentTarget.querySelector("input")?.focus();
    if (event.key !== "Tab") return;
    if (event.target instanceof HTMLElement && event.target.matches('[role="option"]')) event.target.click();
    trigger.current?.focus();
    setIsOpen(false);
  };

  return (
    <span className="relative block min-w-0">
      <Popover
        label={t("app.select.choices")}
        open={isOpen}
        onOpenChange={changeOpen}
        sideOffset={offset}
        onCloseAutoFocus={(event) => {
          if (document.activeElement !== document.body) event.preventDefault();
        }}
        className="z-40 w-[max(var(--radix-popover-trigger-width),240px)] max-tablet:w-[calc(100vw-16px)]"
        trigger={
          <button
            {...buttonProps}
            ref={trigger}
            type="button"
            role="combobox"
            aria-haspopup="dialog"
            aria-required={required}
            aria-invalid={isMissing || buttonProps["aria-invalid"]}
            aria-describedby={describedBy || undefined}
            onKeyDown={openWithKey}
            className={cn(
              "flex h-11 w-full items-center gap-2 rounded-[5px] border border-edge bg-ink px-2.5 text-left text-base text-fg disabled:opacity-60 aria-invalid:border-bin tablet:h-10 tablet:text-sm desktop:h-[34px] desktop:text-[13px]",
              isMono && "font-mono",
              className,
            )}
          >
            {children ?? (
              <>
                <span lang={current?.lang} title={label} className="min-w-0 flex-1 truncate">
                  {label}
                </span>
                <ChevronDown aria-hidden className="size-4 shrink-0 text-muted" />
              </>
            )}
          </button>
        }
      >
        <div onKeyDown={keepKeyInside} onPaste={(event) => event.stopPropagation()} className="flex min-h-0 flex-col">
          <PickList
            label={t("app.select.find")}
            noMatch={t("app.select.noMatch")}
            selected={value}
            items={options.map(({ value: option, label: text, lang, isDisabled }) => ({
              value: option,
              text,
              isDisabled,
              label: (
                <span
                  lang={lang}
                  className={cn(
                    "pointer-coarse:block pointer-coarse:py-1 pointer-coarse:wrap-anywhere pointer-coarse:whitespace-normal",
                    !isMono && "font-sans",
                  )}
                >
                  {text}
                </span>
              ),
            }))}
            onPick={pick}
          />
        </div>
      </Popover>
      {required && (
        <input
          key={value}
          required
          aria-hidden
          autoComplete="off"
          tabIndex={-1}
          disabled={buttonProps.disabled}
          defaultValue={value}
          onInvalid={(event) => {
            event.preventDefault();
            setWasRefused(true);
            trigger.current?.focus();
          }}
          className="pointer-events-none absolute inset-0 opacity-0"
        />
      )}
      {isMissing && (
        <span id={problemId} role="alert" className="mt-1.5 block text-xs text-bin">
          {t("app.select.required")}
        </span>
      )}
    </span>
  );
}
