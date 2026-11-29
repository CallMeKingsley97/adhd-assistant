/** 任务列表镜像：任务与步骤都从后端读取，组件不做本地业务缓存。 */
import { create } from "zustand";

import { errorMessage } from "../lib/errors";
import type { Task } from "../lib/ipc";
import { ipc } from "../lib/ipc";

interface TasksState {
  tasks: Task[];
  loading: boolean;
  error: string | null;
  refresh: () => Promise<Task[]>;
  upsert: (task: Task) => void;
  remove: (taskId: string) => void;
}

export const useTasksStore = create<TasksState>((set) => ({
  tasks: [],
  loading: true,
  error: null,

  async refresh() {
    try {
      const tasks = await ipc.taskList({ limit: 100 });
      set({ tasks, loading: false, error: null });
      return tasks;
    } catch (error) {
      set({ loading: false, error: errorMessage(error) });
      return [];
    }
  },

  upsert(task) {
    set((current) => {
      const exists = current.tasks.some((item) => item.id === task.id);
      return {
        tasks: exists
          ? current.tasks.map((item) => (item.id === task.id ? task : item))
          : [task, ...current.tasks],
      };
    });
  },

  remove(taskId) {
    set((current) => ({ tasks: current.tasks.filter((task) => task.id !== taskId) }));
  },
}));
