import type { ReactNode } from 'react'

import { type Words, words } from '@althar/words'

import type { RootProps } from '../../lib/dom/props'
import { cx } from '../../lib/dom/cx'
import { Button } from '../../primitives/Button/Button'
import { Heading, type HeadingLevel } from '../../primitives/Heading/Heading'
import { Menu, MenuItem, MenuRadioGroup, MenuRadioItem, MenuSeparator } from '../../primitives/Menu/Menu'
import { SplitButton } from '../../primitives/SplitButton/SplitButton'
import { VisuallyHidden } from '../../primitives/VisuallyHidden/VisuallyHidden'
import { type HostedRepository, type ProjectSetupText, type SetupHost, SetupRepositories } from '../ProjectSetup/ProjectSetup'
import { under } from './under'
import s from './RepositoryClone.module.css'

/*
 * A repository cloned into a project that has some already: one of the
 * person's own on the code hosts connected, found as it is typed, or one a
 * pasted URL names; then Clone, on one row with what couldn't be read. It
 * lies flat in the section, between hairlines, with no box of its own. Where it lands shows on the row
 * chosen, the usual place unless another is chosen from beside Clone. One
 * on this computer already is added from where it is, not cloned again. A
 * host not connected yet connects in place, in the room the list had, as a
 * new project's does.
 */

export type RepositoryCloneText = Words['kit']['setup']['repositoryClone']

export const repositoryCloneText: RepositoryCloneText = words.kit.setup.repositoryClone

export type RepositoryCloneProps = RootProps<
  'section',
  {
    hosts: readonly SetupHost[]
    /** Null while they are read. */
    repositories: readonly HostedRepository[] | null
    /** The hosts whose repositories couldn't be read, by id. */
    failed?: readonly string[]
    onRetry?: () => void
    query: string
    onQuery: (query: string) => void
    /** A repository a pasted URL names: shown alone, in place of those found. */
    pasted?: HostedRepository | null
    chosen: string | null
    onChoose: (id: string) => void
    onConnect: (host: string) => void
    /** A host being connected, in place: its walk, in the room the list had. */
    connecting?: ReactNode
    /** The folder it is cloned into, as the person knows the place; null where there's nowhere usual yet. */
    where: string | null
    /** Asks the person where it goes. */
    onWhere: () => void
    onClone: () => void
    onCancel: () => void
    /** The list's height, kept whatever it shows. */
    height?: number
    headingLevel?: HeadingLevel
    text?: Partial<RepositoryCloneText>
  }
>

export function RepositoryClone({
  hosts,
  repositories,
  failed,
  onRetry,
  query,
  onQuery,
  pasted,
  chosen,
  onChoose,
  onConnect,
  connecting,
  where,
  onWhere,
  onClone,
  onCancel,
  height = 220,
  headingLevel = 4,
  text,
  className,
  ...rest
}: RepositoryCloneProps) {
  const t = { ...repositoryCloneText, ...text }
  const picked = chosen === null ? undefined : pasted?.id === chosen ? pasted : (repositories ?? []).find((one) => one.id === chosen)
  const here = picked?.here ?? null
  // Where the one chosen lands: in the place shown, under its name.
  const landing = picked === undefined || here !== null || where === null ? null : under(where, picked.name)
  return (
    <section className={cx(s.clone, className)} aria-label={t.title} {...rest}>
      <VisuallyHidden>
        <Heading level={headingLevel}>{t.title}</Heading>
      </VisuallyHidden>
      <SetupRepositories
        hosts={hosts}
        repositories={repositories}
        {...(failed === undefined ? {} : { failed })}
        {...(onRetry === undefined ? {} : { onRetry })}
        query={query}
        onQuery={onQuery}
        {...(pasted === undefined ? {} : { pasted })}
        chosen={chosen}
        onChoose={onChoose}
        onConnect={onConnect}
        {...(connecting === undefined ? {} : { connecting })}
        landing={landing}
        height={height}
        actions={
          <>
            <Button size="small" variant="quiet" onClick={onCancel}>
              {t.cancel}
            </Button>
            {here !== null ? (
              <Button size="small" variant="signal" icon="plus" onClick={onClone}>
                {t.add}
              </Button>
            ) : (
              <SplitButton
                size="small"
                variant="signal"
                icon="download"
                disabled={picked === undefined}
                onClick={onClone}
                moreLabel={t.where}
                menu={(trigger) => (
                  <Menu label={t.where} trigger={trigger} align="end">
                    {where !== null && (
                      <>
                        <MenuRadioGroup label={t.goesIn} value={where} onChange={() => undefined}>
                          <MenuRadioItem value={where}>{where}</MenuRadioItem>
                        </MenuRadioGroup>
                        <MenuSeparator />
                      </>
                    )}
                    <MenuItem icon="folder" onSelect={onWhere}>
                      {t.elsewhere}
                    </MenuItem>
                  </Menu>
                )}
              >
                {t.clone}
              </SplitButton>
            )}
          </>
        }
        {...(t.list === undefined ? {} : { text: t.list })}
      />
    </section>
  )
}
