/** 任务列表镜像：任务与步骤都从后端读取，组件不做本地业务缓存。 */
import { create } from "zustand";

import { assertDataGeneration, errorMessage } from "../lib/errors";
import type { Task, TaskStatus } from "../lib/ipc";
import { ipc } from "../lib/ipc";
import { dataGeneration } from "./data.store";

interface TasksState {
  tasks: Task[];
  loading: boolean;
  error: string | null;
  refresh: () => Promise<Task[]>;
  ensureByIds: (taskIds: string[], owner?: "plan") => Promise<Task[]>;
  replacePlanReferences: (taskIds: string[]) => void;
  upsert: (task: Task) => void;
  remove: (taskId: string) => void;
  clear: () => void;
}

const OPEN_STATUSES: TaskStatus[] = ["captured", "ready", "scheduled", "active"];
const PAGE_SIZE = 200;

function orderedTasks(tasks: Task[]): Task[] {
  return Array.from(new Map(tasks.map((task) => [task.id, task])).values()).sort(
    (a, b) => Date.parse(b.createdAt) - Date.parse(a.createdAt) || (a.id < b.id ? 1 : a.id > b.id ? -1 : 0),
  );
}

export const useTasksStore = create<TasksState>((set, get) => {
  let refreshSequence = 0;
  let mutationSequence = 0;
  let ensureSequence = 0;
  const versions = new Map<string, number>();
  const ensureRequests = new Map<string, number>();
  const referencedIds = new Set<string>();
  const planReferencedIds = new Set<string>();
  const isReferenced = (id: string): boolean => referencedIds.has(id) || planReferencedIds.has(id);

  return {
  tasks: [],
  loading: true,
  error: null,

  async refresh() {
    const generation = dataGeneration();
    const request = ++refreshSequence;
    const before = mutationSequence;
    set({ loading: true, error: null });
    try {
      const pages = await Promise.all(OPEN_STATUSES.map(async (status) => {
        const result: Task[] = [];
        let cursor: string | undefined;
        while (request === refreshSequence) {
          const page = await ipc.taskList({ status, limit: PAGE_SIZE, cursor });
          assertDataGeneration(generation);
          if (request !== refreshSequence) return [];
          result.push(...page);
          if (page.length < PAGE_SIZE) break;
          const last = page[page.length - 1];
          const next = `${new Date(last.createdAt).toISOString()}|${last.id}`;
          if (next === cursor) throw new Error("任务分页游标没有推进，请重试。");
          cursor = next;
        }
        return result;
      }));
      assertDataGeneration(generation);
      if (request !== refreshSequence) return get().tasks;
      const listed = orderedTasks(pages.flat());
      const missingReferences = Array.from(new Set([...referencedIds, ...planReferencedIds]))
        .filter((id) => !listed.some((task) => task.id === id));
      const deletedReferences: string[] = [];
      const references = await Promise.all(missingReferences.map(async (id) => {
        try {
          return await ipc.taskGet(id);
        } catch (caught) {
          if ((caught as { code?: string })?.code === "E002") {
            deletedReferences.push(id);
            return null;
          }
          throw caught;
        }
      }));
      assertDataGeneration(generation);
      if (request !== refreshSequence) return get().tasks;
      const current = get().tasks;
      const unchanged = [...listed, ...references.filter((task): task is Task => task !== null && isReferenced(task.id))]
        .filter((task) => (versions.get(task.id) ?? 0) <= before);
      const changed = current.filter((task) => (versions.get(task.id) ?? 0) > before);
      const tasks = orderedTasks([...unchanged, ...changed]);
      // 成功刷新也是新快照，阻止更早开始的 taskGet 把它覆盖成旧内容。
      for (const task of unchanged) versions.set(task.id, ++mutationSequence);
      for (const id of deletedReferences) {
        if ((versions.get(id) ?? 0) > before) continue;
        referencedIds.delete(id);
        planReferencedIds.delete(id);
        versions.set(id, ++mutationSequence);
      }
      set({ tasks, loading: false, error: null });
      return tasks;
    } catch (error) {
      assertDataGeneration(generation);
      if (request !== refreshSequence) return get().tasks;
      set({ loading: false, error: errorMessage(error) });
      throw error;
    }
  },

  async ensureByIds(taskIds, owner) {
    const generation = dataGeneration();
    // plan 引用由权威计划替换；旧编辑层的迟到水合不能重新登记昨日引用。
    const ids = Array.from(new Set(taskIds)).filter((id) => owner !== "plan" || planReferencedIds.has(id));
    const missing = ids.filter((id) => !get().tasks.some((task) => task.id === id));
    for (const id of ids) {
      // 发起时登记，后续刷新也必须重核尚在途的引用；版本表示请求开始顺序。
      if (owner !== "plan") referencedIds.add(id);
      versions.set(id, ++mutationSequence);
    }
    const requests = missing.map((id) => {
      const request = ++ensureSequence;
      ensureRequests.set(id, request);
      return { id, request, version: versions.get(id) ?? 0 };
    });
    const responses = await Promise.allSettled(requests.map(({ id }) => ipc.taskGet(id)));
    assertDataGeneration(generation);
    const loaded: Task[] = [];
    for (const [index, response] of responses.entries()) {
      const { id, request, version } = requests[index];
      if (ensureRequests.get(id) !== request || (versions.get(id) ?? 0) !== version) continue;
      if (response.status === "rejected") {
        set({ error: errorMessage(response.reason) });
        throw response.reason;
      }
      loaded.push(response.value);
    }
    if (loaded.length) set((current) => ({ tasks: orderedTasks([...current.tasks, ...loaded]), error: null }));
    return get().tasks.filter((task) => ids.includes(task.id));
  },

  replacePlanReferences(taskIds) {
    const next = new Set(taskIds);
    const released = new Set([...planReferencedIds].filter((id) => !next.has(id) && !referencedIds.has(id)));
    planReferencedIds.clear();
    for (const id of next) planReferencedIds.add(id);
    for (const id of released) {
      versions.set(id, ++mutationSequence);
      ensureRequests.delete(id);
    }
    if (released.size) {
      set((current) => ({
        tasks: current.tasks.filter((task) => !released.has(task.id) || OPEN_STATUSES.includes(task.status)),
      }));
    }
  },

  upsert(task) {
    versions.set(task.id, ++mutationSequence);
    set((current) => {
      return {
        tasks: orderedTasks([...current.tasks, task]),
      };
    });
  },

  remove(taskId) {
    versions.set(taskId, ++mutationSequence);
    referencedIds.delete(taskId);
    planReferencedIds.delete(taskId);
    set((current) => ({ tasks: current.tasks.filter((task) => task.id !== taskId) }));
  },

  clear() {
    refreshSequence += 1;
    mutationSequence = 0;
    ensureSequence += 1;
    versions.clear();
    ensureRequests.clear();
    referencedIds.clear();
    planReferencedIds.clear();
    set({ tasks: [], loading: false, error: null });
  },
  };
});
