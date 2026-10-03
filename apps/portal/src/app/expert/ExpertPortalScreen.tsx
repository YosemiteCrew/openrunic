'use client';

import { useCallback, useState } from 'react';
import { Badge, Button, Card, EmptyState } from '@openrunic/ui';
import { AsyncBoundary } from '@/components/AsyncBoundary';
import { PageHeader } from '@/components/PageHeader';
import { getPortalApi } from '@/lib/api';
import type { ExpertProfileValue, PortalApi } from '@/lib/api/types';
import { formatDate, formatDateTime, formatMoneyWithCode } from '@/lib/format';
import { useTranslator } from '@/lib/i18n/messages';
import { useAsync } from '@/lib/useAsync';

export interface ExpertPortalScreenProps {
  api?: PortalApi;
}

const FIELD_KEYS: Record<ExpertProfileValue['field'], string> = {
  email: 'portal.expert.profile.email',
  phone: 'portal.expert.profile.phone',
  affiliation: 'portal.expert.profile.affiliation',
  specialty: 'portal.expert.profile.specialty',
  professionalId: 'portal.expert.profile.professionalId',
  disclosureConsent: 'portal.expert.profile.disclosureConsent',
};

const ENGAGEMENT_STATUS_KEYS = {
  invited: 'portal.expert.engagement.status.invited',
  active: 'portal.expert.engagement.status.active',
  complete: 'portal.expert.engagement.status.complete',
} as const;

const PAYMENT_STATUS_KEYS = {
  pending: 'portal.expert.payment.pending',
  released: 'portal.expert.payment.released',
} as const;

export function ExpertPortalScreen({ api = getPortalApi() }: Readonly<ExpertPortalScreenProps>) {
  const t = useTranslator();
  const load = useCallback(() => api.getExpertWorkspace(), [api]);
  const { state, reload } = useAsync(load);
  const [editing, setEditing] = useState<ExpertProfileValue['field'] | null>(null);
  const [value, setValue] = useState('');
  const [deliverable, setDeliverable] = useState('');
  const [disputeReason, setDisputeReason] = useState('');
  const [busy, setBusy] = useState(false);
  const [actionFailed, setActionFailed] = useState(false);

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setActionFailed(false);
    try {
      await action();
      reload();
      return true;
    } catch {
      setActionFailed(true);
      return false;
    } finally {
      setBusy(false);
    }
  };

  return (
    <main className="expert-portal" id="portal-main">
      <PageHeader
        overline={t('portal.expert.overline')}
        title={t('portal.expert.title')}
        lede={t('portal.expert.lede')}
      />
      {actionFailed ? <p role="alert">{t('portal.expert.actionError')}</p> : null}

      <AsyncBoundary
        state={state}
        loadingKey="portal.expert.loading"
        errorKey="portal.expert.error"
        onRetry={reload}
        isEmpty={() => false}
        empty={<EmptyState icon="user" title="" message="" />}
      >
        {(workspace) => (
          <div className="portal-stack">
            <Card overline={workspace.organisationName} title={workspace.expertName}>
              <p className="or-small">
                {workspace.accessEndsOn
                  ? t('portal.expert.accessEnds', { date: formatDate(t, workspace.accessEndsOn) })
                  : t('portal.expert.accessOpen')}
              </p>
            </Card>

            <section aria-labelledby="expert-profile-title">
              <h2 id="expert-profile-title">{t('portal.expert.profile.title')}</h2>
              <p>{t('portal.expert.profile.help')}</p>
              <div className="expert-grid">
                {workspace.profile.map((item) => (
                  <Card
                    key={item.field}
                    overline={t(FIELD_KEYS[item.field])}
                    title={item.curatedValue}
                  >
                    {item.proposedValue ? (
                      <p className="or-small">
                        {t('portal.expert.profile.proposed', { value: item.proposedValue })}
                      </p>
                    ) : null}
                    {item.proposalStatus === 'pending' ? (
                      <Badge tone="neutral">{t('portal.expert.profile.pending')}</Badge>
                    ) : null}
                    {item.proposalStatus === 'rejected' && item.rejectionReason ? (
                      <p role="status">
                        {t('portal.expert.profile.rejected', { reason: item.rejectionReason })}
                      </p>
                    ) : null}
                    {editing === item.field ? (
                      <div className="expert-form">
                        <label htmlFor={`expert-${item.field}`}>
                          {t('portal.expert.profile.newValue')}
                        </label>
                        <input
                          id={`expert-${item.field}`}
                          required
                          value={value}
                          onChange={(event) => setValue(event.target.value)}
                        />
                        <Button
                          disabled={busy}
                          onClick={async () => {
                            try {
                              const saved = await run(() =>
                                api.proposeExpertProfileValue(item.field, value)
                              );
                              if (!saved) return;
                              setEditing(null);
                              setValue('');
                            } catch {
                              setActionFailed(true);
                            }
                          }}
                        >
                          {t('portal.expert.profile.submit')}
                        </Button>
                      </div>
                    ) : (
                      <Button
                        variant="secondary"
                        onClick={() => {
                          setEditing(item.field);
                          setValue(item.proposedValue ?? item.curatedValue);
                        }}
                      >
                        {t('portal.expert.profile.edit')}
                      </Button>
                    )}
                  </Card>
                ))}
              </div>
            </section>

            <section aria-labelledby="expert-engagements-title">
              <h2 id="expert-engagements-title">{t('portal.expert.engagements.title')}</h2>
              <div className="portal-stack">
                {workspace.engagements.map((engagement) => (
                  <Card
                    key={engagement.id}
                    overline={t(ENGAGEMENT_STATUS_KEYS[engagement.status])}
                    title={engagement.title}
                  >
                    <h3>{t('portal.expert.agreement.title')}</h3>
                    <p>{engagement.agreement.title}</p>
                    {engagement.agreement.status === 'awaiting-signature' ? (
                      <Button
                        disabled={busy}
                        onClick={() =>
                          void run(() => api.signExpertAgreement(engagement.agreement.id))
                        }
                      >
                        {t('portal.expert.agreement.sign')}
                      </Button>
                    ) : (
                      <Badge tone="success">
                        {t('portal.expert.agreement.signed', {
                          date: formatDateTime(t, engagement.agreement.signedAt ?? ''),
                        })}
                      </Badge>
                    )}

                    <h3>{t('portal.expert.deliverables.title')}</h3>
                    <ul>
                      {engagement.deliverables.map((item) => (
                        <li key={item.id}>
                          {item.title} - {t(PAYMENT_STATUS_KEYS[item.paymentStatus])}
                        </li>
                      ))}
                    </ul>
                    <div
                      className="expert-form"
                      onSubmit={async (event) => {
                        event.preventDefault();
                        try {
                          const saved = await run(() =>
                            api.submitExpertDeliverable(engagement.id, deliverable)
                          );
                          if (saved) setDeliverable('');
                        } catch {
                          setActionFailed(true);
                        }
                      }}
                    >
                      <label htmlFor={`deliverable-${engagement.id}`}>
                        {t('portal.expert.deliverables.label')}
                      </label>
                      <input
                        id={`deliverable-${engagement.id}`}
                        required
                        value={deliverable}
                        onChange={(event) => setDeliverable(event.target.value)}
                      />
                      <Button
                        disabled={busy}
                        onClick={async () => {
                          try {
                            const saved = await run(() =>
                              api.submitExpertDeliverable(engagement.id, deliverable)
                            );
                            if (saved) setDeliverable('');
                          } catch {
                            setActionFailed(true);
                          }
                        }}
                      >
                        {t('portal.expert.deliverables.submit')}
                      </Button>
                    </div>
                  </Card>
                ))}
              </div>
            </section>

            <section aria-labelledby="expert-transfers-title">
              <h2 id="expert-transfers-title">{t('portal.expert.transfers.title')}</h2>
              <p>{t('portal.expert.transfers.help')}</p>
              <div className="portal-stack">
                {workspace.transfers.map((transfer) => (
                  <Card
                    key={transfer.id}
                    overline={formatDate(t, transfer.occurredOn)}
                    title={transfer.description}
                  >
                    <p>{formatMoneyWithCode(t, transfer.amount)}</p>
                    {transfer.disputeOpen ? (
                      <Badge tone="neutral">{t('portal.expert.dispute.open')}</Badge>
                    ) : (
                      <div className="expert-form">
                        <label htmlFor={`dispute-${transfer.id}`}>
                          {t('portal.expert.dispute.reason')}
                        </label>
                        <textarea
                          id={`dispute-${transfer.id}`}
                          required
                          value={disputeReason}
                          onChange={(event) => setDisputeReason(event.target.value)}
                        />
                        <Button
                          disabled={busy}
                          variant="secondary"
                          onClick={async () => {
                            try {
                              const saved = await run(() =>
                                api.disputeExpertTransfer(transfer.id, disputeReason)
                              );
                              if (saved) setDisputeReason('');
                            } catch {
                              setActionFailed(true);
                            }
                          }}
                        >
                          {t('portal.expert.dispute.submit')}
                        </Button>
                      </div>
                    )}
                  </Card>
                ))}
              </div>
            </section>
          </div>
        )}
      </AsyncBoundary>
    </main>
  );
}
