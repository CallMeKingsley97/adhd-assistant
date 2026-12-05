/** 清库边界：只作废前端结果，不取消已经进入后端的命令。 */
import { useCallback, useEffect, useRef, useState } from "react";
import { create } from "zustand";

export const useDataStore = create<{
  generation: number;
  advance: () => void;
}>((set) => ({
  generation: 0,
  advance: () => set((state) => ({ generation: state.generation + 1 })),
}));

export function dataGeneration(): number {
  return useDataStore.getState().generation;
}

export function isCurrentGeneration(generation: number): boolean {
  return generation === dataGeneration();
}

/** 业务子树按世代重建；异步回调还必须同时核查原世代与组件存活。 */
export function useDataGuard(): () => boolean {
  const [generation] = useState(dataGeneration);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => { alive.current = false; };
  }, []);
  return useCallback(() => alive.current && isCurrentGeneration(generation), [generation]);
}
