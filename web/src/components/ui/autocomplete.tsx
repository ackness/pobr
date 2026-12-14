import type { ComponentProps } from "react"
import * as AutocompletePrimitive from "@ui-sdk/react/autocomplete"
import { createAutocompleteController } from "@ui-sdk/react/autocomplete"
import { cn } from "cn"

function Autocomplete({
  ...props
}: ComponentProps<typeof AutocompletePrimitive.Autocomplete>) {
  return <AutocompletePrimitive.Autocomplete {...props} />
}

function AutocompleteInput({
  className,
  ...props
}: Omit<ComponentProps<typeof AutocompletePrimitive.AutocompleteInput>, "className"> & {
  className?: string
}) {
  return (
    <AutocompletePrimitive.AutocompleteInput
      className={cn(
        "h-8 w-full min-w-0 rounded-2xl border border-border bg-input/50 dark:border-input/80 px-2.5 py-1 text-base transition-[color,box-shadow] duration-200 outline-none placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/30 disabled:pointer-events-none disabled:cursor-not-allowed disabled:opacity-50 aria-invalid:border-destructive aria-invalid:ring-3 aria-invalid:ring-destructive/20 md:text-sm dark:aria-invalid:border-destructive/50 dark:aria-invalid:ring-destructive/40",
        className
      )}
      {...props}
    />
  )
}

function AutocompleteContent({
  className,
  side = "bottom",
  align = "start",
  sideOffset = 6,
  collisionPadding = 8,
  ...props
}: Omit<ComponentProps<typeof AutocompletePrimitive.AutocompleteContent>, "className"> & {
  className?: string
}) {
  return (
    <AutocompletePrimitive.AutocompleteContent
      side={side}
      align={align}
      sideOffset={sideOffset}
      collisionPadding={collisionPadding}
      className={cn(
        "m-0 p-0 max-h-(--available-height) overflow-hidden rounded-lg border border-input bg-popover text-popover-foreground shadow-lg outline-none",
        className
      )}
      {...props}
    />
  )
}

function AutocompleteList({
  className,
  ...props
}: Omit<ComponentProps<typeof AutocompletePrimitive.AutocompleteList>, "className"> & {
  className?: string
}) {
  return (
    <AutocompletePrimitive.AutocompleteList
      className={cn("overflow-y-auto overscroll-contain p-1", className)}
      {...props}
    />
  )
}

function AutocompleteItem({
  className,
  ...props
}: Omit<ComponentProps<typeof AutocompletePrimitive.AutocompleteItem>, "className"> & {
  className?: string
}) {
  return (
    <AutocompletePrimitive.AutocompleteItem
      className={cn(
        "relative flex cursor-pointer select-none outline-none data-disabled:pointer-events-none data-disabled:opacity-50",
        className
      )}
      {...props}
    />
  )
}

function AutocompleteEmpty({
  className,
  ...props
}: Omit<ComponentProps<typeof AutocompletePrimitive.AutocompleteEmpty>, "className"> & {
  className?: string
}) {
  return (
    <AutocompletePrimitive.AutocompleteEmpty
      className={cn("py-4 text-center text-sm text-muted-foreground", className)}
      {...props}
    />
  )
}

export {
  Autocomplete,
  AutocompleteContent,
  AutocompleteEmpty,
  AutocompleteInput,
  AutocompleteItem,
  AutocompleteList,
  createAutocompleteController,
}
