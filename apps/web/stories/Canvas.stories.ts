import type { Meta, StoryObj } from '@storybook/svelte';
import { expect, waitFor } from 'storybook/test';
import ViewSample from './ViewSample.svelte';
import { storyElement } from './interactions.ts';

const meta = {
  title: 'Views/Canvas',
  component: ViewSample,
  args: { kind: 'canvas' },
  play: async ({ canvasElement, args }) => {
    const root = await storyElement(canvasElement, '[data-testid="canvas"]');
    const count = typeof args.count === 'number' ? args.count : 8;
    await waitFor(() => expect(root.querySelectorAll('[data-canvas-card]')).toHaveLength(count));
    if (count > 1)
      await expect(root.querySelectorAll('[data-canvas-arrow]').length).toBeGreaterThan(0);
    const adds = root.querySelectorAll('[data-testid="canvas-add-card"]');
    await expect(adds).toHaveLength(args.readOnly ? 0 : 1);
  },
} satisfies Meta<typeof ViewSample>;
export default meta;
type Story = StoryObj<typeof meta>;
export const Cards: Story = {};
export const Empty: Story = { args: { count: 0 } };
export const ReadOnly: Story = { args: { readOnly: true } };
export const Narrow: Story = { args: { narrow: true } };
