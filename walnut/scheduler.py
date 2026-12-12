import time

from .agent import LeaseLost


def tick(queue, make_agent, emit=print, report=print, now=None):
    now = int(time.time()) if now is None else now
    queue.enqueue_due(now)
    failed = False
    for job_id in queue.pending(now):
        try:
            job = queue.start(job_id, make_agent)
            if job is None:
                continue
            agent, turn = job
            answer = agent.run(turn)
            if queue.finish(job_id):
                emit(answer)
        except LeaseLost:
            continue
        except Exception as error:
            report(f"job {job_id}: {error}")
            failed = True
    return int(failed)
