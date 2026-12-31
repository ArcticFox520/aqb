from fastapi import APIRouter

from app.api.v1 import (
    ai,
    answers,
    backups,
    banks,
    documents,
    exams,
    favorites,
    generation,
    grading,
    knowledge,
    practice,
    questions,
    review,
    statistics,
    system,
    tasks,
    wrong,
)

api_router = APIRouter(prefix="/api/v1")
api_router.include_router(system.router)
api_router.include_router(documents.router)
api_router.include_router(tasks.router)
api_router.include_router(ai.router)
api_router.include_router(knowledge.router)
api_router.include_router(banks.router)
api_router.include_router(questions.router)
api_router.include_router(generation.router)
api_router.include_router(practice.router)
api_router.include_router(answers.router)
api_router.include_router(grading.router)
api_router.include_router(wrong.router)
api_router.include_router(favorites.router)
api_router.include_router(review.router)
api_router.include_router(statistics.router)
api_router.include_router(exams.router)
api_router.include_router(backups.router)
