import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { ExpertPortalScreen } from '@/app/expert/ExpertPortalScreen';
import { stubApi } from '@/__tests__/support';

describe('ExpertPortalScreen', () => {
  it('shows only the invitation-scoped workspace and omits internal review fields', async () => {
    render(<ExpertPortalScreen api={stubApi()} />);

    expect(await screen.findByText('Scientific education roundtable')).toBeInTheDocument();
    expect(screen.getByText('Alex Example')).toBeInTheDocument();
    expect(screen.queryByText(/fair market value/i)).not.toBeInTheDocument();
    expect(screen.queryByText(/aggregate spend/i)).not.toBeInTheDocument();
    expect(screen.queryByText(/conflict review/i)).not.toBeInTheDocument();
  });

  it('stores a profile edit as a pending proposal without replacing the curated value', async () => {
    const api = stubApi();
    render(<ExpertPortalScreen api={api} />);
    await screen.findByText('Example University');

    const editButtons = screen.getAllByRole('button', { name: 'Propose a change' });
    await userEvent.click(editButtons[1] as HTMLElement);
    const input = screen.getByLabelText('Proposed value');
    await userEvent.clear(input);
    await userEvent.type(input, 'Example College');
    await userEvent.click(screen.getByRole('button', { name: 'Send for review' }));

    await waitFor(() => expect(screen.getByText('Example University')).toBeInTheDocument());
    expect(screen.getByText('Proposed value: Example College')).toBeInTheDocument();
    expect(screen.getAllByText('Awaiting review').length).toBeGreaterThan(0);
  });

  it('signs the agreement and opens a transfer dispute', async () => {
    const api = stubApi();
    render(<ExpertPortalScreen api={api} />);
    await screen.findByText('Speaker agreement');

    await userEvent.click(screen.getByRole('button', { name: 'Sign agreement' }));
    expect(await screen.findByText(/Signed/)).toBeInTheDocument();

    await userEvent.type(
      screen.getByLabelText('What needs to be corrected?'),
      'The date is wrong.'
    );
    await userEvent.click(screen.getByRole('button', { name: 'Raise dispute' }));
    expect(await screen.findByText('Dispute submitted')).toBeInTheDocument();
  });

  it('submits a deliverable against its engagement', async () => {
    const api = stubApi();
    render(<ExpertPortalScreen api={api} />);
    await screen.findByText('Scientific education roundtable');

    await userEvent.type(
      screen.getByLabelText('New deliverable or time entry'),
      'Roundtable slides'
    );
    await userEvent.click(screen.getByRole('button', { name: 'Submit deliverable' }));

    expect(await screen.findByText(/Roundtable slides - Payment pending/)).toBeInTheDocument();
  });

  it('does not submit an empty deliverable', async () => {
    const api = stubApi();
    const submit = vi.spyOn(api, 'submitExpertDeliverable');
    render(<ExpertPortalScreen api={api} />);
    await screen.findByText('Scientific education roundtable');

    await userEvent.click(screen.getByRole('button', { name: 'Submit deliverable' }));

    expect(submit).not.toHaveBeenCalled();
  });

  it('keeps an edit open when saving fails', async () => {
    const api = stubApi({
      proposeExpertProfileValue: () => Promise.reject(new Error('Unavailable')),
    });
    render(<ExpertPortalScreen api={api} />);
    await screen.findByText('Example University');

    await userEvent.click(screen.getAllByRole('button', { name: 'Propose a change' })[1]!);
    await userEvent.click(screen.getByRole('button', { name: 'Send for review' }));

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'That change was not saved. Try again.'
    );
    expect(screen.getByLabelText('Proposed value')).toBeInTheDocument();
  });
});
