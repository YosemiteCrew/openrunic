import { appCatalogue, createTranslator } from '@openrunic/i18n';
import type { Metadata } from 'next';
import { resolveLocale } from '@/lib/i18n/locale';
import { ExpertPortalScreen } from './ExpertPortalScreen';

export async function generateMetadata(): Promise<Metadata> {
  const t = createTranslator(appCatalogue, await resolveLocale());
  return { title: t('portal.expert.page.title'), description: t('portal.expert.page.description') };
}

export default function ExpertPortalPage() {
  return <ExpertPortalScreen />;
}
