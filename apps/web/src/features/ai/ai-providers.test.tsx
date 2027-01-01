import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { AqbClientError } from '@/lib/api-contract'
import type {
  AiUsageFilter,
  UpdateModel,
  UpdateProvider,
} from '@/lib/contracts/ai'
import {
  makeMockClient,
  mockAiBindings,
  mockAiModel,
  mockAiProbeResult,
  mockAiProvider,
  mockAiUsage,
} from '@/test/mock-client'
import { renderWithClient } from '@/test/render'
import { AiProvidersPage } from './ai-providers-page'

function renderPage(client: ReturnType<typeof makeMockClient>) {
  return renderWithClient(<AiProvidersPage />, client)
}

function lastUsageFilter(
  list: ReturnType<typeof vi.fn>,
): AiUsageFilter {
  const calls = list.mock.calls
  return calls[calls.length - 1]?.[0] as AiUsageFilter
}

describe('AiProvidersPage', () => {
  it('renders providers, models, bindings and usage without exposing keys', async () => {
    const provider = mockAiProvider({
      id: 'provider-1',
      name: 'OpenAI',
      base_url: 'https://api.test/v1',
      has_api_key: true,
      api_key_hint: '4321',
      enabled: true,
      last_test_status: 'ok',
    })
    const model = mockAiModel({
      id: 'model-1',
      provider_id: 'provider-1',
      model_name: 'gpt-x',
      display_name: 'GPT X',
      context_window: 8192,
      max_output_tokens: 1024,
      default_temperature: 0.2,
      capabilities: {
        structured_output: {
          supported: true,
          source: 'probe',
          checked_at: 100,
          note: null,
        },
        json_mode: {
          supported: true,
          source: 'manual',
          checked_at: 101,
          note: null,
        },
      },
      last_probe_status: 'partial',
    })
    const usage = mockAiUsage({
      provider_name: 'OpenAI',
      model_name: 'gpt-x',
      request_type: 'probe_connectivity',
      status: 'success',
      latency_ms: 120,
      total_tokens: 42,
    })
    renderPage(
      makeMockClient({
        ai: {
          providers: { list: vi.fn(async () => [provider]) },
          models: { list: vi.fn(async () => [model]) },
          bindings: {
            get: vi.fn(async () =>
              mockAiBindings({
                bindings: {
                  knowledge_extraction: 'model-1',
                  question_generation: null,
                },
                models: [model],
              }),
            ),
          },
          usage: {
            list: vi.fn(async () => ({
              items: [usage],
              total: 1,
              page: 1,
              page_size: 20,
            })),
          },
        },
      }),
    )

    const providerRegion = await screen.findByRole('region', {
      name: 'Provider 列表',
    })
    expect(await within(providerRegion).findByText('OpenAI')).toBeInTheDocument()
    expect(within(providerRegion).getByText('https://api.test/v1')).toBeInTheDocument()
    expect(
      within(providerRegion).getByText('已配置 · 末 4 位 4321'),
    ).toBeInTheDocument()
    expect(within(providerRegion).getByText('正常')).toBeInTheDocument()

    const modelRegion = await screen.findByRole('region', {
      name: '模型列表',
    })
    expect(await within(modelRegion).findByText('gpt-x')).toBeInTheDocument()
    expect(within(modelRegion).getByText('GPT X')).toBeInTheDocument()
    expect(within(modelRegion).getByText('OpenAI')).toBeInTheDocument()
    expect(
      within(modelRegion).getByText(/结构化输出：支持（探测）/),
    ).toBeInTheDocument()
    expect(
      within(modelRegion).getByText(/JSON 模式：支持（手动）/),
    ).toBeInTheDocument()
    expect(within(modelRegion).getByText('部分可用')).toBeInTheDocument()

    const usageRegion = await screen.findByRole('region', {
      name: '用量记录',
    })
    expect(await within(usageRegion).findByText('共 1 条')).toBeInTheDocument()
    expect(
      within(usageRegion).getByText('probe_connectivity'),
    ).toBeInTheDocument()
    expect(within(usageRegion).getByText('120 ms')).toBeInTheDocument()
    expect(within(usageRegion).getByText('42')).toBeInTheDocument()

    await waitFor(() =>
      expect(screen.getByLabelText('知识点提取')).toHaveValue('model-1'),
    )
    expect(screen.getByLabelText('题目生成')).toHaveValue('')
  })

  it('creates a provider with a password key and clears it from the DOM', async () => {
    const list = vi.fn(async () => [])
    const create = vi.fn(async () =>
      mockAiProvider({
        name: 'New Provider',
        has_api_key: true,
        api_key_hint: '7788',
      }),
    )
    renderPage(
      makeMockClient({
        ai: { providers: { list, create } },
      }),
    )
    await screen.findByText('暂无 Provider')

    await userEvent.click(
      screen.getByRole('button', { name: '新建 Provider' }),
    )
    const dialog = await screen.findByRole('dialog')
    await userEvent.type(
      within(dialog).getByLabelText('名称'),
      'New Provider',
    )
    await userEvent.type(
      within(dialog).getByLabelText('Base URL'),
      'https://api.example/v1',
    )
    await userEvent.type(
      within(dialog).getByLabelText('API Key'),
      'sk-super-secret-7788',
    )
    await userEvent.type(
      within(dialog).getByLabelText('自定义 Headers（每行 Name: Value）'),
      'X-Test: yes',
    )
    await userEvent.click(
      within(dialog).getByRole('button', { name: '保存' }),
    )

    await waitFor(() =>
      expect(create).toHaveBeenCalledWith({
        name: 'New Provider',
        base_url: 'https://api.example/v1',
        api_key: 'sk-super-secret-7788',
        timeout_seconds: 60,
        max_retries: 2,
        custom_headers: { 'X-Test': 'yes' },
        enabled: true,
      }),
    )
    await waitFor(() =>
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument(),
    )
    expect(document.body.textContent).not.toContain('sk-super-secret-7788')
    expect(
      screen.queryByDisplayValue('sk-super-secret-7788'),
    ).not.toBeInTheDocument()
    await waitFor(() =>
      expect(list.mock.calls.length).toBeGreaterThanOrEqual(2),
    )
  })

  it('edits a provider without resending a blank key, clears or replaces it', async () => {
    const provider = mockAiProvider({
      id: 'provider-1',
      name: 'Old',
      base_url: 'https://old.test/v1',
      has_api_key: true,
      api_key_hint: '1234',
      custom_headers: { 'X-A': '1' },
      timeout_seconds: 30,
      max_retries: 1,
      enabled: true,
    })
    const update = vi.fn(async (id: string, request: UpdateProvider) => {
      void id
      void request
      return provider
    })
    renderPage(
      makeMockClient({
        ai: {
          providers: {
            list: vi.fn(async () => [provider]),
            update,
          },
        },
      }),
    )
    const providerRegion = await screen.findByRole('region', {
      name: 'Provider 列表',
    })
    expect(await within(providerRegion).findByText('Old')).toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: '编辑 Old' }))
    let dialog = await screen.findByRole('dialog')
    expect(within(dialog).getByLabelText('API Key')).toHaveValue('')
    const nameInput = within(dialog).getByLabelText('名称')
    await userEvent.clear(nameInput)
    await userEvent.type(nameInput, 'Renamed')
    await userEvent.click(
      within(dialog).getByRole('button', { name: '保存' }),
    )

    await waitFor(() => expect(update).toHaveBeenCalledTimes(1))
    const [firstId, firstRequest] = update.mock.calls[0] as [
      string,
      UpdateProvider,
    ]
    expect(firstId).toBe('provider-1')
    expect(firstRequest).toEqual({
      name: 'Renamed',
      base_url: 'https://old.test/v1',
      clear_api_key: false,
      timeout_seconds: 30,
      max_retries: 1,
      custom_headers: { 'X-A': '1' },
      enabled: true,
    })
    expect(firstRequest).not.toHaveProperty('api_key')
    await waitFor(() =>
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument(),
    )

    await userEvent.click(screen.getByRole('button', { name: '编辑 Old' }))
    dialog = await screen.findByRole('dialog')
    await userEvent.click(
      within(dialog).getByRole('checkbox', { name: '清除现有 API Key' }),
    )
    expect(within(dialog).getByLabelText('API Key')).toBeDisabled()
    await userEvent.click(
      within(dialog).getByRole('button', { name: '保存' }),
    )
    await waitFor(() => expect(update).toHaveBeenCalledTimes(2))
    const secondRequest = update.mock.calls[1]?.[1] as UpdateProvider
    expect(secondRequest.clear_api_key).toBe(true)
    expect(secondRequest).not.toHaveProperty('api_key')
    await waitFor(() =>
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument(),
    )

    await userEvent.click(screen.getByRole('button', { name: '编辑 Old' }))
    dialog = await screen.findByRole('dialog')
    await userEvent.type(
      within(dialog).getByLabelText('API Key'),
      'sk-new-secret-0001',
    )
    await userEvent.click(
      within(dialog).getByRole('button', { name: '保存' }),
    )
    await waitFor(() => expect(update).toHaveBeenCalledTimes(3))
    const thirdRequest = update.mock.calls[2]?.[1] as UpdateProvider
    expect(thirdRequest.api_key).toBe('sk-new-secret-0001')
    expect(thirdRequest.clear_api_key).toBe(false)
  })

  it('shows provider delete conflicts and retries with force', async () => {
    const provider = mockAiProvider({ id: 'provider-1', name: 'Bound' })
    const remove = vi
      .fn()
      .mockRejectedValueOnce(
        new AqbClientError('Provider 仍被 AI 用途绑定，无法删除', {
          code: 40905,
          status: 409,
        }),
      )
      .mockResolvedValueOnce(undefined)
    renderPage(
      makeMockClient({
        ai: {
          providers: {
            list: vi.fn(async () => [provider]),
            delete: remove,
          },
        },
      }),
    )
    const providerRegion = await screen.findByRole('region', {
      name: 'Provider 列表',
    })
    expect(await within(providerRegion).findByText('Bound')).toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: '删除 Bound' }))
    const dialog = await screen.findByRole('alertdialog')
    await userEvent.click(within(dialog).getByRole('button', { name: '删除' }))

    await waitFor(() =>
      expect(remove).toHaveBeenCalledWith('provider-1', false),
    )
    expect(
      await within(dialog).findByText(
        'Provider 仍被 AI 用途绑定，无法删除',
      ),
    ).toBeInTheDocument()

    await userEvent.click(
      within(dialog).getByRole('checkbox', { name: '强制解除绑定并删除' }),
    )
    await userEvent.click(within(dialog).getByRole('button', { name: '删除' }))
    await waitFor(() =>
      expect(remove).toHaveBeenCalledWith('provider-1', true),
    )
    await waitFor(() =>
      expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument(),
    )
  })

  it('probes a provider and renders the check result', async () => {
    const provider = mockAiProvider({
      id: 'provider-1',
      name: 'Probe Me',
    })
    const probe = vi.fn(async () =>
      mockAiProbeResult({
        checks: [
          {
            check: 'connectivity',
            ok: true,
            supported: true,
            error: null,
          },
        ],
        provider,
        model: null,
      }),
    )
    const list = vi.fn(async () => [provider])
    renderPage(
      makeMockClient({
        ai: { providers: { list, test: probe } },
      }),
    )
    const providerRegion = await screen.findByRole('region', {
      name: 'Provider 列表',
    })
    expect(
      await within(providerRegion).findByText('Probe Me'),
    ).toBeInTheDocument()

    await userEvent.click(
      screen.getByRole('button', { name: '探测 Probe Me' }),
    )
    await waitFor(() =>
      expect(probe).toHaveBeenCalledWith('provider-1', {}),
    )
    expect(
      await screen.findByText('探测结果 · Probe Me'),
    ).toBeInTheDocument()
    expect(screen.getByText('连通性：通过')).toBeInTheDocument()
    await waitFor(() =>
      expect(list.mock.calls.length).toBeGreaterThanOrEqual(2),
    )
  })

  it('shows a provider probe failure message', async () => {
    const provider = mockAiProvider({ id: 'provider-1', name: 'Broken' })
    renderPage(
      makeMockClient({
        ai: {
          providers: {
            list: vi.fn(async () => [provider]),
            test: vi
              .fn()
              .mockRejectedValue(
                new AqbClientError('Provider 不存在', {
                  code: 40401,
                  status: 404,
                }),
              ),
          },
        },
      }),
    )
    const providerRegion = await screen.findByRole('region', {
      name: 'Provider 列表',
    })
    expect(
      await within(providerRegion).findByText('Broken'),
    ).toBeInTheDocument()

    await userEvent.click(
      screen.getByRole('button', { name: '探测 Broken' }),
    )
    expect(await screen.findByText('Provider 不存在')).toBeInTheDocument()
    expect(screen.queryByText('探测结果 · Broken')).not.toBeInTheDocument()
  })

  it('creates a model with serialized capabilities', async () => {
    const provider = mockAiProvider({ id: 'provider-1', name: 'OpenAI' })
    const create = vi.fn(async () => mockAiModel())
    renderPage(
      makeMockClient({
        ai: {
          providers: { list: vi.fn(async () => [provider]) },
          models: {
            list: vi.fn(async () => []),
            create,
          },
        },
      }),
    )
    await screen.findByText('暂无模型')

    await userEvent.click(
      screen.getByRole('button', { name: '新建模型' }),
    )
    const dialog = await screen.findByRole('dialog')
    expect(within(dialog).getByLabelText('Provider')).toHaveValue(
      'provider-1',
    )
    await userEvent.type(
      within(dialog).getByLabelText('模型名称'),
      'gpt-5',
    )
    await userEvent.type(
      within(dialog).getByLabelText('显示名称'),
      'GPT 5',
    )
    await userEvent.type(
      within(dialog).getByLabelText('上下文窗口'),
      '8192',
    )
    await userEvent.type(
      within(dialog).getByLabelText('最大输出'),
      '2048',
    )
    await userEvent.type(
      within(dialog).getByLabelText('默认温度'),
      '0.3',
    )
    await userEvent.selectOptions(
      within(dialog).getByLabelText('结构化输出'),
      'true',
    )
    await userEvent.selectOptions(
      within(dialog).getByLabelText('JSON 模式'),
      'true',
    )
    await userEvent.selectOptions(
      within(dialog).getByLabelText('视觉'),
      'false',
    )
    await userEvent.click(
      within(dialog).getByRole('button', { name: '保存' }),
    )

    await waitFor(() =>
      expect(create).toHaveBeenCalledWith({
        provider_id: 'provider-1',
        model_name: 'gpt-5',
        display_name: 'GPT 5',
        context_window: 8192,
        max_output_tokens: 2048,
        default_temperature: 0.3,
        capabilities: {
          structured_output: {
            supported: true,
            source: 'manual',
            checked_at: null,
            note: null,
          },
          json_mode: {
            supported: true,
            source: 'manual',
            checked_at: null,
            note: null,
          },
          vision: {
            supported: false,
            source: 'manual',
            checked_at: null,
            note: null,
          },
        },
        enabled: true,
      }),
    )
    await waitFor(() =>
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument(),
    )
  })

  it('omits unchanged model capabilities and sends them when edited', async () => {
    const provider = mockAiProvider({ id: 'provider-1', name: 'OpenAI' })
    const model = mockAiModel({
      id: 'model-1',
      provider_id: 'provider-1',
      model_name: 'gpt-x',
      display_name: 'Old Display',
      context_window: 4096,
      max_output_tokens: 1024,
      default_temperature: 0.7,
      capabilities: {
        structured_output: {
          supported: true,
          source: 'probe',
          checked_at: 100,
          note: null,
        },
      },
      enabled: true,
    })
    const update = vi.fn(async (id: string, request: UpdateModel) => {
      void id
      void request
      return model
    })
    renderPage(
      makeMockClient({
        ai: {
          providers: { list: vi.fn(async () => [provider]) },
          models: {
            list: vi.fn(async () => [model]),
            update,
          },
        },
      }),
    )
    expect(await screen.findByText('gpt-x')).toBeInTheDocument()

    await userEvent.click(
      screen.getByRole('button', { name: '编辑模型 gpt-x' }),
    )
    let dialog = await screen.findByRole('dialog')
    const displayName = within(dialog).getByLabelText('显示名称')
    await userEvent.clear(displayName)
    await userEvent.type(displayName, 'New Display')
    await userEvent.click(
      within(dialog).getByRole('button', { name: '保存' }),
    )

    await waitFor(() => expect(update).toHaveBeenCalledTimes(1))
    const firstRequest = update.mock.calls[0]?.[1] as UpdateModel
    expect(firstRequest).toEqual({
      model_name: 'gpt-x',
      display_name: 'New Display',
      context_window: 4096,
      max_output_tokens: 1024,
      default_temperature: 0.7,
      enabled: true,
    })
    expect(firstRequest).not.toHaveProperty('capabilities')
    await waitFor(() =>
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument(),
    )

    await userEvent.click(
      screen.getByRole('button', { name: '编辑模型 gpt-x' }),
    )
    dialog = await screen.findByRole('dialog')
    await userEvent.selectOptions(
      within(dialog).getByLabelText('结构化输出'),
      'false',
    )
    await userEvent.click(
      within(dialog).getByRole('button', { name: '保存' }),
    )
    await waitFor(() => expect(update).toHaveBeenCalledTimes(2))
    const secondRequest = update.mock.calls[1]?.[1] as UpdateModel
    expect(secondRequest.capabilities).toEqual({
      structured_output: {
        supported: false,
        source: 'manual',
        checked_at: null,
        note: null,
      },
    })
  })

  it('shows model delete conflicts and retries with force', async () => {
    const provider = mockAiProvider({ id: 'provider-1', name: 'OpenAI' })
    const model = mockAiModel({
      id: 'model-1',
      provider_id: 'provider-1',
      model_name: 'gpt-bound',
    })
    const remove = vi
      .fn()
      .mockRejectedValueOnce(
        new AqbClientError('模型仍被 AI 用途绑定，无法删除', {
          code: 40905,
          status: 409,
        }),
      )
      .mockResolvedValueOnce(undefined)
    renderPage(
      makeMockClient({
        ai: {
          providers: { list: vi.fn(async () => [provider]) },
          models: {
            list: vi.fn(async () => [model]),
            delete: remove,
          },
        },
      }),
    )
    expect(await screen.findByText('gpt-bound')).toBeInTheDocument()

    await userEvent.click(
      screen.getByRole('button', { name: '删除模型 gpt-bound' }),
    )
    const dialog = await screen.findByRole('alertdialog')
    await userEvent.click(within(dialog).getByRole('button', { name: '删除' }))
    await waitFor(() =>
      expect(remove).toHaveBeenCalledWith('model-1', false),
    )
    expect(
      await within(dialog).findByText('模型仍被 AI 用途绑定，无法删除'),
    ).toBeInTheDocument()
    await userEvent.click(
      within(dialog).getByRole('checkbox', { name: '强制解除绑定并删除' }),
    )
    await userEvent.click(within(dialog).getByRole('button', { name: '删除' }))
    await waitFor(() =>
      expect(remove).toHaveBeenCalledWith('model-1', true),
    )
  })

  it('saves and clears purpose bindings', async () => {
    const provider = mockAiProvider({ id: 'provider-1', name: 'OpenAI' })
    const first = mockAiModel({
      id: 'model-1',
      provider_id: 'provider-1',
      model_name: 'first',
    })
    const second = mockAiModel({
      id: 'model-2',
      provider_id: 'provider-1',
      model_name: 'second',
    })
    const bindings = mockAiBindings({
      bindings: {
        knowledge_extraction: 'model-1',
        question_generation: null,
      },
      models: [first, second],
    })
    const set = vi.fn(async () => bindings)
    renderPage(
      makeMockClient({
        ai: {
          providers: { list: vi.fn(async () => [provider]) },
          models: { list: vi.fn(async () => [first, second]) },
          bindings: {
            get: vi.fn(async () => bindings),
            set,
          },
        },
      }),
    )
    await waitFor(() =>
      expect(screen.getByLabelText('知识点提取')).toHaveValue('model-1'),
    )

    await userEvent.selectOptions(
      screen.getByLabelText('知识点提取'),
      'model-2',
    )
    await userEvent.selectOptions(
      screen.getByLabelText('题目生成'),
      'model-1',
    )
    await userEvent.click(
      screen.getByRole('button', { name: '保存绑定' }),
    )
    await waitFor(() =>
      expect(set).toHaveBeenCalledWith({
        knowledge_extraction: 'model-2',
        question_generation: 'model-1',
      }),
    )

    await userEvent.selectOptions(screen.getByLabelText('知识点提取'), '')
    await userEvent.selectOptions(screen.getByLabelText('题目生成'), '')
    await userEvent.click(
      screen.getByRole('button', { name: '保存绑定' }),
    )
    await waitFor(() =>
      expect(set).toHaveBeenLastCalledWith({
        knowledge_extraction: null,
        question_generation: null,
      }),
    )
  })

  it('shows backend errors when saving bindings fails', async () => {
    const provider = mockAiProvider({ id: 'provider-1', name: 'OpenAI' })
    const model = mockAiModel({
      id: 'model-1',
      provider_id: 'provider-1',
      model_name: 'first',
    })
    renderPage(
      makeMockClient({
        ai: {
          providers: { list: vi.fn(async () => [provider]) },
          models: { list: vi.fn(async () => [model]) },
          bindings: {
            get: vi.fn(async () =>
              mockAiBindings({
                bindings: {
                  knowledge_extraction: null,
                  question_generation: null,
                },
                models: [model],
              }),
            ),
            set: vi
              .fn()
              .mockRejectedValue(
                new AqbClientError('绑定的模型已禁用', {
                  code: 40905,
                  status: 409,
                }),
              ),
          },
        },
      }),
    )
    await waitFor(() =>
      expect(screen.getByLabelText('知识点提取')).toBeInTheDocument(),
    )
    await userEvent.selectOptions(
      screen.getByLabelText('知识点提取'),
      'model-1',
    )
    await userEvent.click(
      screen.getByRole('button', { name: '保存绑定' }),
    )
    expect(
      await screen.findByText('绑定的模型已禁用'),
    ).toBeInTheDocument()
  })

  it('filters and paginates usage records', async () => {
    const provider = mockAiProvider({ id: 'provider-1', name: 'OpenAI' })
    const model = mockAiModel({
      id: 'model-1',
      provider_id: 'provider-1',
      model_name: 'gpt-x',
    })
    const list = vi.fn(async (filter?: AiUsageFilter) => ({
      items: [mockAiUsage()],
      total: 45,
      page: filter?.page ?? 1,
      page_size: filter?.page_size ?? 20,
    }))
    renderPage(
      makeMockClient({
        ai: {
          providers: { list: vi.fn(async () => [provider]) },
          models: { list: vi.fn(async () => [model]) },
          usage: { list },
        },
      }),
    )
    await screen.findByText('共 45 条')
    expect(list).toHaveBeenCalledWith({
      page: 1,
      page_size: 20,
    })
    expect(screen.getByText('第 1 / 3 页')).toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: '下一页' }))
    await waitFor(() =>
      expect(lastUsageFilter(list)).toEqual({
        page: 2,
        page_size: 20,
      }),
    )

    await userEvent.selectOptions(
      screen.getByLabelText('状态'),
      'error',
    )
    await waitFor(() =>
      expect(lastUsageFilter(list)).toMatchObject({
        status: 'error',
        page: 1,
      }),
    )

    await userEvent.selectOptions(
      screen.getByLabelText('服务商'),
      'provider-1',
    )
    await waitFor(() =>
      expect(lastUsageFilter(list)).toMatchObject({
        provider_id: 'provider-1',
        status: 'error',
        page: 1,
      }),
    )
    expect(lastUsageFilter(list).model_id).toBeUndefined()

    await userEvent.selectOptions(
      screen.getByLabelText('模型'),
      'model-1',
    )
    await waitFor(() =>
      expect(lastUsageFilter(list)).toMatchObject({
        provider_id: 'provider-1',
        model_id: 'model-1',
      }),
    )

    await userEvent.type(
      screen.getByLabelText('请求类型'),
      'probe',
    )
    await waitFor(() =>
      expect(lastUsageFilter(list)).toMatchObject({
        request_type: 'probe',
        page: 1,
      }),
    )
  })
})
