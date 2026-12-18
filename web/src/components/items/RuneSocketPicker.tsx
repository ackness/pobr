import { searchMatcher } from '../../lib/searchMatch';
import { useSearchAliases } from '../../hooks/useSearchAliases';
import { Fragment, useId, useMemo, useState } from 'react';
import { bindT, type Lang } from '../../lib/i18n';
import { upgradeT } from '../../lib/upgradeText';
import { AppButton, AppInput } from '../shared/controls';
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle, DialogTrigger } from '../ui/dialog';
import { RadioGroup, RadioGroupItem } from '../ui/radio-group';
import { resolveItemArt, useArtManifest } from '../../lib/artAtlas';
import { ItemArtFrame } from './Poe2ItemFrame';

export interface RuneChoice {
  value: string;
  label: string;
  group?: string;
  effects: string[];
  /** English effect lines, the source the Chinese search aliases are translated from. */
  aliasLines: string[];
  searchText: string;
}

export function RuneSocketPicker({ lang, socket, destination, current, options, disabled, onApply }: {
  lang: Lang; socket: string; destination: string; current: RuneChoice; options: RuneChoice[];
  disabled: boolean; onApply: (name: string) => void;
}) {
  const tt = bindT(lang);
  const manifest = useArtManifest();
  const pickerId = useId();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [value, setValue] = useState(current.value);
  const currentArt = current.value ? resolveItemArt(manifest, { name: current.value }) : null;
  const entries = useMemo(() => options.map(option => [option.value, ...option.aliasLines]), [options]);
  const alternate = useSearchAliases(entries, query, lang);
  const match = searchMatcher(query);
  const visible = options.filter((option, i) => match(option.searchText, alternate[i]));
  const candidate = options.find(option => option.value === value);
  const changed = candidate && candidate.value !== current.value;
  const searchLabel = tt('items.augmentSearch');

  return <div className="app-select rune-socket">
    <Dialog open={open} onOpenChange={next => {
      if (next) { setQuery(''); setValue(current.value); }
      setOpen(next);
    }}>
      <DialogTrigger render={<AppButton role="combobox" aria-label={socket} aria-expanded={open} aria-controls={pickerId} disabled={disabled} />}>
        <span className="rune-socket-number" aria-hidden="true">{socket}</span>
        {currentArt && <ItemArtFrame manifest={manifest} frame={currentArt} size="mini" className="rune-socket-art" />}
        {current.label}
      </DialogTrigger>
      {open && <DialogContent className="rune-picker" showCloseButton={false}>
        <DialogTitle>{destination}</DialogTitle>
        <DialogDescription>
          {tt('items.augmentCurrent').replace('{name}', current.label)}
          {(current.effects.length > 0 || current.value) && <span className="rune-picker-effects">
            {current.effects.length ? current.effects.join(' · ') : tt('items.augmentEffectUnavailable')}
          </span>}
        </DialogDescription>
        <AppInput type="search" aria-label={searchLabel} placeholder={searchLabel} value={query} onChange={event => setQuery(event.target.value)} />
        <RadioGroup
          id={pickerId}
          className="rune-picker-options"
          aria-label={tt('items.augmentChoices')}
          value={value}
          onValueChange={next => { if (next !== null) setValue(next); }}
        >
          {visible.length === 0 && <p role="status">{upgradeT(lang, 'noMatchingAugment')}</p>}
          {visible.map((option, index) => {
            const optionArt = option.value ? resolveItemArt(manifest, { name: option.value }) : null;
            return <Fragment key={option.value}>
            {option.group && option.group !== visible[index - 1]?.group && <p className="rune-picker-group">{option.group}</p>}
            <label className="rune-picker-option">
              <RadioGroupItem value={option.value} />
              {optionArt && <ItemArtFrame manifest={manifest} frame={optionArt} size="mini" lazy className="rune-picker-art" />}
              <span>{option.label}{option.effects[0] && <small>{option.effects[0]}</small>}</span>
            </label>
          </Fragment>;
          })}
        </RadioGroup>
        {changed && <div className="rune-picker-preview" aria-live="polite">
          <strong>{tt('items.augmentPreview').replace('{name}', candidate.label)}</strong>
          {candidate.effects.map((effect, index) => <span key={index}>{effect}</span>)}
        </div>}
        <div className="rune-picker-actions">
          <DialogClose render={<AppButton />}>{tt('items.cancel')}</DialogClose>
          <AppButton className="button-primary" disabled={disabled || !changed} onClick={() => {
            if (!changed) return;
            setOpen(false);
            onApply(candidate.value);
          }}>{tt(current.value ? (candidate?.value ? 'items.augmentReplace' : 'items.augmentRemove') : 'items.augmentInsert')}</AppButton>
        </div>
      </DialogContent>}
    </Dialog>
  </div>;
}
