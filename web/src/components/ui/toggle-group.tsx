import { createContext, useContext, useMemo, type ComponentProps, type CSSProperties, type ReactNode } from "react"
import { SegmentedControl, SegmentedControlItem } from "@ui-sdk/react/segmented-control"
import { ToggleGroup as ToggleGroupPrimitive, Toggle as TogglePrimitive } from "@ui-sdk/react/toggle"
import { type VariantProps } from "class-variance-authority"
import { cn } from "cn"

import { toggleVariants } from "@/components/ui/toggle"

const ToggleGroupContext = createContext<
  VariantProps<typeof toggleVariants> & {
    spacing?: number
    orientation?: "horizontal" | "vertical"
    single?: boolean
  }
>({
  size: "default",
  variant: "default",
  spacing: 2,
  orientation: "horizontal",
  single: false,
})

type SingleToggleGroupProps = Omit<
  ComponentProps<typeof SegmentedControl>,
  "children" | "value" | "defaultValue" | "onValueChange"
> & {
  type: "single"
  value?: string
  defaultValue?: string
  onValueChange?: (value: string) => void
  children?: ReactNode
}

type MultipleToggleGroupProps = Omit<
  ComponentProps<typeof ToggleGroupPrimitive>,
  "children"
> & {
  type?: "multiple"
  children?: ReactNode
}

type ToggleGroupProps = (SingleToggleGroupProps | MultipleToggleGroupProps) &
  VariantProps<typeof toggleVariants> & {
    spacing?: number
    orientation?: "horizontal" | "vertical"
  }

function ToggleGroup(allProps: ToggleGroupProps) {
  const {
    className,
    variant,
    size,
    spacing = 2,
    orientation = "horizontal",
    children,
  } = allProps
  const single = allProps.type === "single"
  const contextValue = useMemo(
    () => ({ variant, size, spacing, orientation, single }),
    [variant, size, spacing, orientation, single]
  )
  const sharedClass = cn(
    "group/toggle-group relative flex w-fit flex-row items-center gap-[--spacing(var(--gap))] data-[spacing=0]:data-[variant=outline]:rounded-2xl data-vertical:flex-col data-vertical:items-stretch",
    className
  )

  if (allProps.type === "single") {
    const {
      type: _type,
      className: _className,
      variant: _variant,
      size: _size,
      spacing: _spacing,
      orientation: _orientation,
      children: _children,
      value,
      defaultValue,
      onValueChange,
      ...rest
    } = allProps
    return (
      <SegmentedControl
        data-variant={variant}
        data-size={size}
        data-spacing={spacing}
        orientation={orientation}
        style={{ "--gap": spacing } as CSSProperties}
        className={sharedClass}
        value={value ?? null}
        defaultValue={defaultValue ?? null}
        onValueChange={
          onValueChange
            ? next => {
                if (next !== null) onValueChange(next)
              }
            : undefined
        }
        {...rest}
      >
        <ToggleGroupContext value={contextValue}>
          {children}
        </ToggleGroupContext>
      </SegmentedControl>
    )
  }

  const {
    type: _type,
    className: _className,
    variant: _variant,
    size: _size,
    spacing: _spacing,
    orientation: _orientation,
    children: _children,
    ...rest
  } = allProps
  return (
    <ToggleGroupPrimitive
      data-variant={variant}
      data-size={size}
      data-spacing={spacing}
      orientation={orientation}
      style={{ "--gap": spacing } as CSSProperties}
      className={sharedClass}
      {...rest}
    >
      <ToggleGroupContext value={contextValue}>
        {children}
      </ToggleGroupContext>
    </ToggleGroupPrimitive>
  )
}

function ToggleGroupItem({
  className,
  children,
  variant = "default",
  size = "default",
  value,
  disabled,
  ...props
}: Omit<
  ComponentProps<typeof TogglePrimitive>,
  "pressed" | "defaultPressed" | "onPressedChange" | "value" | "children"
> & {
  value: string
  children?: ReactNode
} & VariantProps<typeof toggleVariants>) {
  const context = useContext(ToggleGroupContext)
  const itemClass = cn(
    "shrink-0 group-data-[spacing=0]/toggle-group:rounded-none group-data-[spacing=0]/toggle-group:px-2 group-data-[spacing=0]/toggle-group:shadow-none focus:z-10 focus-visible:z-10 group-data-[spacing=0]/toggle-group:has-data-[icon=inline-end]:pr-1.5 group-data-[spacing=0]/toggle-group:has-data-[icon=inline-start]:pl-1.5 group-data-horizontal/toggle-group:data-[spacing=0]:first:rounded-l-2xl group-data-vertical/toggle-group:data-[spacing=0]:first:rounded-t-2xl group-data-horizontal/toggle-group:data-[spacing=0]:last:rounded-r-2xl group-data-vertical/toggle-group:data-[spacing=0]:last:rounded-b-2xl data-pressed:bg-muted data-checked:bg-muted group-data-horizontal/toggle-group:data-[spacing=0]:data-[variant=outline]:border-l-0 group-data-vertical/toggle-group:data-[spacing=0]:data-[variant=outline]:border-t-0 group-data-horizontal/toggle-group:data-[spacing=0]:data-[variant=outline]:first:border-l group-data-vertical/toggle-group:data-[spacing=0]:data-[variant=outline]:first:border-t",
    toggleVariants({
      variant: context.variant || variant,
      size: context.size || size,
    }),
    className
  )

  if (context.single) {
    return (
      <SegmentedControlItem
        data-variant={context.variant || variant}
        data-size={context.size || size}
        data-spacing={context.spacing}
        value={value}
        disabled={disabled}
        className={itemClass}
        {...(props as Omit<ComponentProps<typeof SegmentedControlItem>, "value" | "disabled" | "className">)}
      >
        {children}
      </SegmentedControlItem>
    )
  }

  return (
    <TogglePrimitive
      data-variant={context.variant || variant}
      data-size={context.size || size}
      data-spacing={context.spacing}
      value={value}
      disabled={disabled}
      className={itemClass}
      {...props}
    >
      {children}
    </TogglePrimitive>
  )
}

export { ToggleGroup, ToggleGroupItem }
